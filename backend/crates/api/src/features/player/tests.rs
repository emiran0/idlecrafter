use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::test_support::{TestApp, key, rules};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

fn has_key(v: &Value, name: &str) -> bool {
    match v {
        Value::Object(m) => m.iter().any(|(k, v)| k == name || has_key(v, name)),
        Value::Array(a) => a.iter().any(|v| has_key(v, name)),
        _ => false,
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn new_player_gets_the_starting_kit(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = app.register("alice").await.token("access_token");
    let r = app.state(&token).await;
    let kit = &rules().config.starting_kit;
    assert_eq!(r.gold(), kit.gold.get());
    assert_eq!(r.body["state"]["energy"], kit.energy);
    for (item, qty) in &kit.items {
        assert_eq!(r.qty(item.as_str()), *qty, "{item:?}");
    }
    for eq in &kit.equipment {
        let ids = r.instances(eq.as_str());
        assert_eq!(ids.len(), 1, "{eq:?}");
        let inst = r.instance(ids[0]);
        // Starting tools produce right away.
        assert_eq!(inst["enabled"], true);
        assert!(inst["next_tick_at"].is_string());
    }
    // Every category is listed with its level.
    assert_eq!(
        r.body["state"]["categories"].as_object().unwrap().len(),
        rules().categories.len()
    );
    assert_ne!(r.body["state"]["quests"]["open"], serde_json::json!([]));
    // Seeds and the id counter never leave the server.
    for secret in ["seed", "slot_seed", "next_id"] {
        assert!(!has_key(&r.body, secret), "{secret} leaked");
    }
    // A second read changes nothing but time.
    let again = app.state(&token).await;
    assert_eq!(
        again.body["state"]["inventory"],
        r.body["state"]["inventory"]
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn producers_work_while_away(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let pick = app.craft_ready(&token, user, "mining.pickaxe").await;
    let r = app
        .send(
            axum::http::Method::PATCH,
            &format!("/v1/equipment/{pick}"),
            Some(json!({ "enabled": true })),
            &token,
        )
        .await;
    r.assert(StatusCode::OK);
    let before = r.qty("mining.stone");
    app.advance(600); // 120 ticks at 50 % stone
    let after = app.state(&token).await;
    assert!(after.qty("mining.stone") > before);
    assert!(
        after.body["state"]["stats"]
            .as_object()
            .unwrap()
            .keys()
            .any(|k| k.contains("mining.stone"))
    );
    // Settling persisted the progress: the same instant read again gives the same numbers.
    assert_eq!(
        app.state(&token).await.qty("mining.stone"),
        after.qty("mining.stone")
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn offline_progress_is_capped(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let pick = app.craft_ready(&token, user, "mining.pickaxe").await;
    app.send(
        axum::http::Method::PATCH,
        &format!("/v1/equipment/{pick}"),
        Some(json!({ "enabled": true })),
        &token,
    )
    .await
    .assert(StatusCode::OK);
    let cap = i64::try_from(rules().config.offline_cap_secs).unwrap();
    let p = &rules().producers[&(key("mining.pickaxe"), 1)];
    let max_ticks = cap / i64::try_from(p.tick_seconds).unwrap() + 1;
    app.advance(cap * 10);
    let token = app
        .login("alice", crate::test_support::PASSWORD)
        .await
        .token("access_token");
    let r = app.state(&token).await;
    let total: u64 = p.outputs.iter().map(|o| r.qty(o.item.as_str())).sum();
    assert!(
        i64::try_from(total).unwrap() <= max_ticks * 2,
        "{total} > cap"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn parallel_reads_settle_once(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let pick = app.craft_ready(&token, user, "mining.pickaxe").await;
    app.send(
        axum::http::Method::PATCH,
        &format!("/v1/equipment/{pick}"),
        Some(json!({ "enabled": true })),
        &token,
    )
    .await
    .assert(StatusCode::OK);
    app.advance(3600);
    let reads = app
        .parallel(
            8,
            axum::http::Method::GET,
            "/v1/me/state",
            None,
            &token,
            &[],
        )
        .await;
    let first = reads[0].body["state"]["inventory"].clone();
    for r in &reads {
        assert_eq!(
            r.body["state"]["inventory"], first,
            "every read sees one settle"
        );
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn categories_carry_level_progress(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("climber").await;
    let fresh = app.state(&token).await;
    let mining = &fresh.body["state"]["categories"]["mining"];
    assert_eq!(mining["level"], 1);
    assert_eq!(mining["level_xp"], 0);
    assert!(mining["next_level_xp"].as_u64().unwrap() > 0);

    app.set_level(user, "mining", 3).await;
    let r = app.state(&token).await;
    let m = &r.body["state"]["categories"]["mining"];
    let (xp, start) = (m["xp"].as_u64().unwrap(), m["level_xp"].as_u64().unwrap());
    assert_eq!(m["level"], 3);
    assert!(start <= xp, "{m}");
    assert!(m["next_level_xp"].as_u64().is_none_or(|n| n > xp), "{m}");
}
