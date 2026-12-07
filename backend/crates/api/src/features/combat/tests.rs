//! Phase 5 done-when: deterministic fights, energy never negative in parallel, cook → eat →
//! fight.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::core::clock::Clock as _;
use crate::core::view::to_timestamp;
use crate::test_support::{IP, TestApp, key, rules};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

fn forest_normal_cost() -> u32 {
    rules().biomes[&key("forest")].difficulties[0].energy
}

fn fight_body() -> Value {
    json!({ "biome": "forest", "difficulty": "normal" })
}

async fn set_energy(app: &TestApp, user: uuid::Uuid, energy: u32) {
    app.edit_player(user, |s| s.energy = energy).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn cook_eat_fight(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    set_energy(&app, user, 0).await;
    app.post("/v1/combat/fights", fight_body(), Some(&token))
        .await
        .assert_problem(StatusCode::CONFLICT, "not_enough_energy");

    // Cook: a stove and a meal recipe.
    let stove = app.craft_ready(&token, user, "cooking.stove").await;
    let recipe = rules().recipes[&key("cooking.grilled_trout")].clone();
    let needed = forest_normal_cost();
    let restores = match rules().consumables[&key("cooking.grilled_trout")][0] {
        domain::rules::Effect::RestoreEnergy { amount } => amount,
        ref other => panic!("content changed: {other:?}"),
    };
    let meals = u64::from(needed.div_ceil(restores));
    let ins: Vec<(String, u64)> = recipe
        .inputs
        .iter()
        .map(|(k, q)| (k.as_str().to_owned(), q * meals))
        .collect();
    let refs: Vec<(&str, u64)> = ins.iter().map(|(k, q)| (k.as_str(), *q)).collect();
    app.give(user, &refs).await;
    app.post(
        &format!("/v1/stations/{stove}/jobs"),
        json!({ "recipe": "cooking.grilled_trout", "count": meals }),
        Some(&token),
    )
    .await
    .assert(StatusCode::OK);
    app.advance(i64::try_from(recipe.seconds * meals).unwrap());

    // Eat.
    let r = app
        .post(
            "/v1/items/cooking.grilled_trout/use",
            json!({ "qty": meals }),
            Some(&token),
        )
        .await;
    r.assert(StatusCode::OK);
    let energy = r.body["state"]["energy"].as_u64().unwrap();
    assert!(energy >= u64::from(needed));
    let gold = r.gold();

    // Fight.
    let f = app
        .post("/v1/combat/fights", fight_body(), Some(&token))
        .await;
    f.assert(StatusCode::OK);
    let b = &f.body["battle"];
    assert_eq!(b["energy_spent"], needed);
    assert_eq!(
        f.body["state"]["energy"].as_u64().unwrap(),
        energy - u64::from(needed)
    );
    assert!(b["log"]["entries"].is_array());
    assert!(b["log"]["player_max_hp"].as_u64().unwrap() > 0);
    assert!(b["log"]["monster_max_hp"].as_u64().unwrap() > 0);
    let won = b["log"]["won"].as_bool().unwrap();
    let loot_gold = b["gold"].as_i64().unwrap();
    assert_eq!(
        f.gold(),
        gold + loot_gold,
        "gold changes by exactly the loot"
    );
    if won {
        assert!(b["xp"].as_u64().unwrap() > 0);
        for (item, qty) in b["items"].as_object().unwrap() {
            assert!(f.qty(item) >= qty.as_u64().unwrap());
        }
    } else {
        assert_eq!(loot_gold, 0, "a loss costs only energy (D16)");
    }
    let cat = rules().config.combat.category.as_str().to_owned();
    let xp = |v: &Value| v["state"]["categories"][&cat]["xp"].as_u64().unwrap();
    if won {
        assert!(xp(&f.body) > xp(&r.body), "a win gives combat XP");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn fights_replay_from_their_seed(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let raw: Value = sqlx::query_scalar("SELECT state FROM players WHERE user_id = $1")
        .bind(user)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let mut before: domain::PlayerState = serde_json::from_value(raw).unwrap();

    let f = app
        .post("/v1/combat/fights", fight_body(), Some(&token))
        .await;
    f.assert(StatusCode::OK);
    let id = f.body["battle"]["id"].as_str().unwrap().to_owned();
    let stored = app.get(&format!("/v1/combat/fights/{id}"), &token).await;
    stored.assert(StatusCode::OK);
    assert_eq!(stored.body, f.body["battle"], "stored report = live report");

    let seed = stored.body["seed"].as_u64().unwrap();
    assert!(i64::try_from(seed).is_ok(), "seeds fit Int64 clients");
    let outcome = domain::apply(
        &mut before,
        &rules(),
        to_timestamp(app.clock.now()),
        &domain::Action::Fight {
            biome: key("forest"),
            difficulty: key("normal"),
            seed,
        },
    )
    .unwrap();
    let replayed = serde_json::to_value(outcome.battle.unwrap()).unwrap();
    for (k, v) in replayed.as_object().unwrap() {
        assert_eq!(&stored.body[k], v, "field {k}");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn parallel_fights_never_overdraw_energy(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let cost = forest_normal_cost();
    let n = 3;
    set_energy(&app, user, cost * n).await;
    let results = app
        .parallel(
            9,
            Method::POST,
            "/v1/combat/fights",
            Some(fight_body()),
            &token,
            &[],
        )
        .await;
    let ok = results
        .iter()
        .filter(|r| r.status == StatusCode::OK)
        .count();
    assert_eq!(ok, usize::try_from(n).unwrap());
    assert!(
        results
            .iter()
            .filter(|r| r.status != StatusCode::OK)
            .all(|r| r.code() == "not_enough_energy")
    );
    let s = app.state(&token).await;
    assert_eq!(s.body["state"]["energy"], 0);
    let energy_col: i64 = sqlx::query_scalar("SELECT energy FROM players WHERE user_id = $1")
        .bind(user)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(energy_col, 0);
    let battles: i64 = sqlx::query_scalar("SELECT count(*) FROM battles WHERE user_id = $1")
        .bind(user)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(battles, i64::from(n));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn locked_biomes_open_with_their_unlock(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let caves = rules().biomes[&key("caves")].clone();
    let v = app.get("/v1/combat/biomes", &token).await;
    v.assert(StatusCode::OK);
    let entry = v.body["biomes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["key"] == "caves")
        .cloned()
        .unwrap();
    assert_eq!(entry["unlocked"], false);
    assert_eq!(
        entry["difficulties"][0]["energy_cost"],
        caves.difficulties[0].energy
    );
    let forest = v.body["biomes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["key"] == "forest")
        .cloned()
        .unwrap();
    assert_eq!(forest["unlocked"], true);
    assert_eq!(forest["difficulties"][0]["unlocked"], true);

    let body = json!({ "biome": "caves", "difficulty": "normal" });
    app.post("/v1/combat/fights", body.clone(), Some(&token))
        .await
        .assert_problem(StatusCode::CONFLICT, "locked");

    // Meet the content's unlock: its quest claimed and its levels reached.
    let quest = caves.unlock.quest.clone();
    let levels: Vec<(String, u32)> = caves
        .unlock
        .level
        .iter()
        .map(|(c, l)| (c.as_str().to_owned(), *l))
        .collect();
    app.edit_player(user, |s| {
        if let Some(q) = quest {
            s.quests.open.remove(&q);
            s.quests.claimed.insert(q);
        }
    })
    .await;
    for (c, l) in &levels {
        app.set_level(user, c, *l).await;
    }
    set_energy(&app, user, caves.difficulties[0].energy).await;
    let v = app.get("/v1/combat/biomes", &token).await;
    assert!(
        v.body["biomes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["key"] == "caves" && b["unlocked"] == true)
    );
    app.post("/v1/combat/fights", body, Some(&token))
        .await
        .assert(StatusCode::OK);
    app.post(
        "/v1/combat/fights",
        json!({ "biome": "nowhere", "difficulty": "normal" }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::NOT_FOUND, "unknown_content");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn battles_are_private_and_expire(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, _) = app.player("alice").await;
    let (bob, _) = app.player("bob").await;
    let f = app
        .post("/v1/combat/fights", fight_body(), Some(&alice))
        .await;
    f.assert(StatusCode::OK);
    let id = f.body["battle"]["id"].as_str().unwrap().to_owned();
    app.get(&format!("/v1/combat/fights/{id}"), &bob)
        .await
        .assert_problem(StatusCode::NOT_FOUND, "not_found");
    app.get("/v1/combat/fights/not-a-uuid", &alice)
        .await
        .assert_problem(StatusCode::BAD_REQUEST, "invalid_path");

    app.advance(db::housekeeping::BATTLE_RETENTION_DAYS * 86_400 + 1);
    let purged = db::housekeeping::run(&app.pool, app.clock.now())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(purged.battles, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn retried_fights_happen_once(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, _) = app.player("alice").await;
    let idem = uuid::Uuid::now_v7().to_string();
    let headers = [("idempotency-key", idem.as_str())];
    let call = || {
        app.call(
            Method::POST,
            "/v1/combat/fights",
            Some(fight_body()),
            Some(&token),
            IP,
            &headers,
        )
    };
    let a = call().await;
    a.assert(StatusCode::OK);
    let b = call().await;
    b.assert(StatusCode::OK);
    assert_eq!(a.body["battle"]["id"], b.body["battle"]["id"]);
    let s = app.state(&token).await;
    assert_eq!(
        s.body["state"]["energy"], a.body["state"]["energy"],
        "energy spent once"
    );
}
