use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::test_support::{PASSWORD, TestApp, rules};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

#[sqlx::test(migrator = "MIGRATOR")]
async fn achievements_follow_lifetime_stats(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let r = app.get("/v1/achievements", &token).await;
    r.assert(StatusCode::OK);
    let all = r.body["achievements"].as_array().unwrap();
    assert_eq!(all.len(), rules().achievements.len());
    assert!(
        all.iter()
            .all(|a| a["tiers_reached"] == 0 && a["next_at"] == a["tiers"][0]["at"])
    );

    // Produce stone for the offline cap; the stone achievement's first tier is reached.
    let pick = app.craft_ready(&token, user, "mining.pickaxe").await;
    app.send(
        Method::PATCH,
        &format!("/v1/equipment/{pick}"),
        Some(json!({ "enabled": true })),
        &token,
    )
    .await
    .assert(StatusCode::OK);
    app.advance(i64::try_from(rules().config.offline_cap_secs).unwrap());
    let token = app.login("alice", PASSWORD).await.token("access_token");
    let r = app.get("/v1/achievements", &token).await;
    for a in r.body["achievements"].as_array().unwrap() {
        let value = a["value"].as_u64().unwrap();
        let tiers: Vec<u64> = a["tiers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["at"].as_u64().unwrap())
            .collect();
        let reached = tiers.iter().filter(|at| **at <= value).count();
        assert_eq!(
            a["tiers_reached"].as_u64().unwrap(),
            u64::try_from(reached).unwrap(),
            "{a}"
        );
        assert_eq!(a["next_at"].as_u64(), tiers.get(reached).copied(), "{a}");
    }
    let stone = r.body["achievements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["stat"] == "produced:mining.stone")
        .cloned()
        .unwrap();
    assert!(stone["tiers_reached"].as_u64().unwrap() >= 1, "{stone}");
}
