use axum::http::StatusCode;
use serde_json::json;

use crate::test_support::{TestApp, key, rules};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

#[sqlx::test(migrator = "MIGRATOR")]
async fn equip_unequip_and_upgrade_a_weapon(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let sword = app.craft_ready(&token, user, "combat.copper_sword").await;
    let r = app
        .post(
            &format!("/v1/equipment/{sword}/equip"),
            json!({}),
            Some(&token),
        )
        .await;
    r.assert(StatusCode::OK);
    assert_eq!(r.body["state"]["equipped"]["weapon"], sword);

    let r = app
        .post(
            &format!("/v1/equipment/{sword}/unequip"),
            json!({}),
            Some(&token),
        )
        .await;
    r.assert(StatusCode::OK);
    assert!(r.body["state"]["equipped"].get("weapon").is_none());
    app.post(
        &format!("/v1/equipment/{sword}/unequip"),
        json!({}),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "not_equipped");

    // Upgrade: give plenty of everything the table can ask for.
    let table = rules().equipment[&key("combat.copper_sword")]
        .upgrade_table
        .clone()
        .unwrap();
    let t = rules().upgrade_tables[&table].clone();
    let mut items: Vec<(String, u64)> = t
        .materials
        .iter()
        .map(|m| (m.item.as_str().to_owned(), 1_000_000))
        .collect();
    for extra in t.special.values() {
        items.extend(extra.keys().map(|k| (k.as_str().to_owned(), 1_000_000)));
    }
    let refs: Vec<(&str, u64)> = items.iter().map(|(k, q)| (k.as_str(), *q)).collect();
    app.give(user, &refs).await;
    app.edit_player(user, |s| s.gold = domain::Gold::new(1_000_000_000).unwrap())
        .await;
    let r = app
        .post(
            &format!("/v1/equipment/{sword}/upgrade"),
            json!({}),
            Some(&token),
        )
        .await;
    r.assert(StatusCode::OK);
    assert_eq!(r.instance(sword)["upgrade_level"], 1);
    assert!(r.gold() < 1_000_000_000);
    // The next level's cost comes with the state (D44): exactly what the next upgrade takes.
    let next = r.instance(sword)["next_upgrade"].clone();
    assert_eq!(next["level"], 2);
    let (gold, _) = domain::actions::equipment::upgrade_cost(&t, 2).unwrap();
    assert_eq!(next["gold"], gold.get());
    // What the piece gives now, and what the next level would make of it.
    let stat = |v: &serde_json::Value| v["stats"]["attack"].as_f64().unwrap();
    let base = rules().equipment[&key("combat.copper_sword")].tiers[0].stats["attack"];
    let grown = |level: f64| base * (1.0 + t.stat_growth_pct_per_level / 100.0 * level);
    assert!((stat(&r.instance(sword)) - grown(1.0)).abs() < 1e-9);
    assert!((stat(&next) - grown(2.0)).abs() < 1e-9);
    let before = r.gold();
    let r = app
        .post(
            &format!("/v1/equipment/{sword}/upgrade"),
            json!({}),
            Some(&token),
        )
        .await;
    r.assert(StatusCode::OK);
    assert_eq!(before - r.gold(), gold.get());
    // Equipped gear shows in the combat stats.
    let r = app
        .post(
            &format!("/v1/equipment/{sword}/equip"),
            json!({}),
            Some(&token),
        )
        .await;
    r.assert(StatusCode::OK);
    let attack = r.body["state"]["combat_stats"]["attack"].as_f64().unwrap();
    let base = rules().config.combat.base["attack"];
    assert!(attack > base, "{attack} > {base}");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn tools_cant_be_equipped(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, _) = app.player("alice").await;
    let hands = app.state(&token).await.instances("core.player_hands")[0];
    app.post(
        &format!("/v1/equipment/{hands}/equip"),
        json!({}),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "wrong_kind");
}
