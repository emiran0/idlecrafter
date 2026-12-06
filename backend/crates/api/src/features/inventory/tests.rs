use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::test_support::{IP, TestApp, key, rules};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

fn sell_price(item: &str, qty: u64) -> i64 {
    let r = rules();
    let value = r.items[&key(item)].gold_value.get() * i64::try_from(qty).unwrap();
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let paid = (value as f64 * r.config.quick_sell_mult).floor() as i64;
    paid
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn quick_sell_pays_gold(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, _) = app.player("alice").await;
    let s = app.state(&token).await;
    let r = app
        .post(
            "/v1/inventory/sell",
            json!({ "item": "mining.stone", "qty": 4 }),
            Some(&token),
        )
        .await;
    r.assert(StatusCode::OK);
    assert_eq!(r.qty("mining.stone"), s.qty("mining.stone") - 4);
    assert_eq!(r.gold(), s.gold() + sell_price("mining.stone", 4));
    let have = r.qty("mining.stone");
    app.post(
        "/v1/inventory/sell",
        json!({ "item": "mining.stone", "qty": have + 1 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "insufficient_items");
    app.post(
        "/v1/inventory/sell",
        json!({ "item": "mining.stone", "qty": 0 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_quantity");
    app.post(
        "/v1/inventory/sell",
        json!({ "item": "mining.stone", "qty": -1 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_body");
    app.post(
        "/v1/inventory/sell",
        json!({ "item": "nope.nothing", "qty": 1 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::NOT_FOUND, "unknown_content");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn quest_materials_cant_be_sold(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let untradable = rules()
        .items
        .iter()
        .find(|(_, i)| i.untradable)
        .map(|(k, _)| k.as_str().to_owned())
        .expect("content has an untradable item");
    app.give(user, &[(untradable.as_str(), 1)]).await;
    app.post(
        "/v1/inventory/sell",
        json!({ "item": untradable, "qty": 1 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "untradable");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn eating_restores_energy(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    app.give(user, &[("cooking.grilled_trout", 2)]).await;
    let before = app.state(&token).await.body["state"]["energy"]
        .as_u64()
        .unwrap();
    let r = app
        .post(
            "/v1/items/cooking.grilled_trout/use",
            json!({ "qty": 1 }),
            Some(&token),
        )
        .await;
    r.assert(StatusCode::OK);
    assert!(r.body["state"]["energy"].as_u64().unwrap() > before);
    assert_eq!(r.qty("cooking.grilled_trout"), 1);
    app.post(
        "/v1/items/mining.stone/use",
        json!({ "qty": 1 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "not_consumable");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn parallel_sells_never_double_spend(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let have = app.state(&token).await.qty("mining.stone");
    app.edit_player(user, |s| {
        s.remove_item(&key("mining.stone"), have).unwrap();
        s.add_item(&key("mining.stone"), 10).unwrap();
    })
    .await;
    let gold = app.state(&token).await.gold();
    let results = app
        .parallel(
            20,
            Method::POST,
            "/v1/inventory/sell",
            Some(json!({ "item": "mining.stone", "qty": 1 })),
            &token,
            &[],
        )
        .await;
    let ok = results
        .iter()
        .filter(|r| r.status == StatusCode::OK)
        .count();
    assert_eq!(ok, 10);
    assert!(
        results
            .iter()
            .filter(|r| r.status != StatusCode::OK)
            .all(|r| r.code() == "insufficient_items")
    );
    let s = app.state(&token).await;
    assert_eq!(s.qty("mining.stone"), 0);
    assert_eq!(s.gold(), gold + sell_price("mining.stone", 10));
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'inventory.sell'")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(audited, 10, "one audit row per sale");
    let outbox: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox WHERE topic = $1")
        .bind(format!("player.{user}"))
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert!(outbox >= 10);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn idempotency_keys_replay_without_a_second_effect(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, _) = app.player("alice").await;
    let (bob, _) = app.player("bob").await;
    let idem = uuid::Uuid::now_v7().to_string();
    let idem = idem.as_str();
    let sell = |qty: u64, token: &str| {
        let token = token.to_owned();
        let app = &app;
        async move {
            app.call(
                Method::POST,
                "/v1/inventory/sell",
                Some(json!({ "item": "mining.stone", "qty": qty })),
                Some(&token),
                IP,
                &[("idempotency-key", idem)],
            )
            .await
        }
    };
    let first = sell(2, &token).await;
    first.assert(StatusCode::OK);
    app.advance(5);
    let replay = sell(2, &token).await;
    replay.assert(StatusCode::OK);
    assert_eq!(replay.body, first.body, "stored response, byte for byte");
    let now = app.state(&token).await;
    assert_eq!(
        now.qty("mining.stone"),
        first.qty("mining.stone"),
        "sold once"
    );
    sell(3, &token)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "idempotency_key_reused");
    // Keys are per user.
    sell(2, &bob).await.assert(StatusCode::OK);
    // Parallel retries of one key apply once.
    let k2 = uuid::Uuid::now_v7().to_string();
    let before = app.state(&token).await.qty("mining.stone");
    let results = app
        .parallel(
            6,
            Method::POST,
            "/v1/inventory/sell",
            Some(json!({ "item": "mining.stone", "qty": 1 })),
            &token,
            &[("idempotency-key", k2.as_str())],
        )
        .await;
    assert!(results.iter().all(|r| r.status == StatusCode::OK));
    assert_eq!(app.state(&token).await.qty("mining.stone"), before - 1);
    app.call(
        Method::POST,
        "/v1/inventory/sell",
        Some(json!({ "item": "mining.stone", "qty": 1 })),
        Some(&token),
        IP,
        &[("idempotency-key", "not-a-uuid")],
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_idempotency_key");
}
