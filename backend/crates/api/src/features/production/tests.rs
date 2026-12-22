use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::test_support::TestApp;

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

#[sqlx::test(migrator = "MIGRATOR")]
async fn enable_and_disable_tools(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, _) = app.player("alice").await;
    let hands = app.state(&token).await.instances("core.player_hands")[0];
    let path = format!("/v1/equipment/{hands}");
    let r = app
        .send(
            Method::PATCH,
            &path,
            Some(json!({ "enabled": false })),
            &token,
        )
        .await;
    r.assert(StatusCode::OK);
    assert_eq!(r.instance(hands)["enabled"], false);
    assert!(r.instance(hands)["next_tick_at"].is_null());
    assert!(r.instance(hands).get("tick_seconds").is_none());
    let r = app
        .send(
            Method::PATCH,
            &path,
            Some(json!({ "enabled": true })),
            &token,
        )
        .await;
    r.assert(StatusCode::OK);
    assert_eq!(r.instance(hands)["enabled"], true);
    // The app rolls its countdown over with this between syncs.
    assert!(r.instance(hands)["tick_seconds"].as_u64().unwrap() >= 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn instance_ids_are_per_player(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, _) = app.player("alice").await;
    let (bob, _) = app.player("bob").await;
    // Bob's ids are his own: alice can only address ids in her state.
    let alice_ids = app.state(&alice).await.instances("core.player_hands");
    let bob_state = app.state(&bob).await;
    let unknown = 1 + bob_state.body["state"]["instances"]
        .as_array()
        .unwrap()
        .iter()
        .chain(
            app.state(&alice).await.body["state"]["instances"]
                .as_array()
                .unwrap(),
        )
        .filter_map(|i| i["id"].as_u64())
        .max()
        .unwrap();
    app.send(
        Method::PATCH,
        &format!("/v1/equipment/{unknown}"),
        Some(json!({ "enabled": false })),
        &alice,
    )
    .await
    .assert_problem(StatusCode::NOT_FOUND, "not_found");
    // Disabling "the same id" only touches the caller's own instance.
    app.send(
        Method::PATCH,
        &format!("/v1/equipment/{}", alice_ids[0]),
        Some(json!({ "enabled": false })),
        &alice,
    )
    .await
    .assert(StatusCode::OK);
    let b = app.state(&bob).await;
    assert_eq!(
        b.instance(alice_ids[0])["enabled"],
        bob_state.instance(alice_ids[0])["enabled"]
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn gameplay_needs_a_token(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let r = app
        .call(
            Method::GET,
            "/v1/me/state",
            None,
            None,
            crate::test_support::IP,
            &[],
        )
        .await;
    r.assert_problem(StatusCode::UNAUTHORIZED, "unauthorized");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn producers_stop_at_their_storage_cap(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let rules = crate::test_support::rules();
    let (eq, cap, item) = rules
        .producers
        .iter()
        .find_map(|((eq, tier), p)| {
            let cap = p.storage_cap?;
            (*tier == 1).then(|| {
                (
                    eq.as_str().to_owned(),
                    cap,
                    p.outputs[0].item.as_str().to_owned(),
                )
            })
        })
        .expect("content has a capped producer");
    let id = app.craft_ready(&token, user, &eq).await;
    app.send(
        Method::PATCH,
        &format!("/v1/equipment/{id}"),
        Some(json!({ "enabled": true })),
        &token,
    )
    .await
    .assert(StatusCode::OK);
    app.advance(i64::try_from(rules.config.offline_cap_secs).unwrap());
    let token = app
        .login("alice", crate::test_support::PASSWORD)
        .await
        .token("access_token");
    let r = app.state(&token).await;
    assert!(r.qty(&item) > 0);
    assert!(r.qty(&item) <= cap, "{} > cap {cap}", r.qty(&item));
}
