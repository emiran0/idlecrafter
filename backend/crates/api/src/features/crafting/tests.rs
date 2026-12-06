use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::test_support::{TestApp, key, rules};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

#[sqlx::test(migrator = "MIGRATOR")]
async fn craft_a_tool_and_wait_for_it(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, _) = app.player("alice").await;
    let r = app.state(&token).await;
    let stone = r.qty("mining.stone");
    let craft = rules().equipment[&key("mining.pickaxe")]
        .tier(1)
        .and_then(|t| t.craft.clone())
        .unwrap();
    let cost = craft.inputs[&key("mining.stone")];
    let r = app
        .post(
            "/v1/equipment/craft",
            json!({ "key": "mining.pickaxe", "tier": 1 }),
            Some(&token),
        )
        .await;
    r.assert(StatusCode::OK);
    assert_eq!(r.qty("mining.stone"), stone - cost, "paid at once");
    let id = r.instances("mining.pickaxe")[0];
    assert!(
        r.body["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "equipment_crafted"
                || e.to_string().contains("EquipmentCrafted")
                || e.to_string().contains("equipment_crafted"))
    );
    // Not usable before the craft time.
    if craft.seconds > 0 {
        app.send(
            Method::PATCH,
            &format!("/v1/equipment/{id}"),
            Some(json!({ "enabled": true })),
            &token,
        )
        .await
        .assert_problem(StatusCode::CONFLICT, "not_ready");
    }
    app.advance(i64::try_from(craft.seconds).unwrap());
    app.send(
        Method::PATCH,
        &format!("/v1/equipment/{id}"),
        Some(json!({ "enabled": true })),
        &token,
    )
    .await
    .assert(StatusCode::OK);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn level_gate_and_max_instances(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    // The drill needs a mining level: give the inputs so the level is the only problem.
    let drill = &rules().equipment[&key("mining.drill")];
    let t1 = drill.tier(1).unwrap();
    assert!(t1.level_req > 1, "content changed: pick another gated tool");
    let inputs: Vec<(String, u64)> = t1
        .craft
        .as_ref()
        .unwrap()
        .inputs
        .iter()
        .map(|(k, q)| {
            (
                k.as_str().to_owned(),
                q * u64::from(drill.max_instances + 1),
            )
        })
        .collect();
    let refs: Vec<(&str, u64)> = inputs.iter().map(|(k, q)| (k.as_str(), *q)).collect();
    app.give(user, &refs).await;
    app.post(
        "/v1/equipment/craft",
        json!({ "key": "mining.drill", "tier": 1 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "level_too_low");
    app.set_level(user, "mining", t1.level_req).await;
    for _ in 0..drill.max_instances {
        app.post(
            "/v1/equipment/craft",
            json!({ "key": "mining.drill", "tier": 1 }),
            Some(&token),
        )
        .await
        .assert(StatusCode::OK);
    }
    app.post(
        "/v1/equipment/craft",
        json!({ "key": "mining.drill", "tier": 1 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "max_instances");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn tier_up_an_owned_tool(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let id = app.craft_ready(&token, user, "mining.pickaxe").await;
    let t2 = rules().equipment[&key("mining.pickaxe")]
        .tier(2)
        .cloned()
        .unwrap();
    let inputs: Vec<(String, u64)> = t2
        .craft
        .as_ref()
        .unwrap()
        .inputs
        .iter()
        .map(|(k, q)| (k.as_str().to_owned(), *q))
        .collect();
    let refs: Vec<(&str, u64)> = inputs.iter().map(|(k, q)| (k.as_str(), *q)).collect();
    app.give(user, &refs).await;
    let body = json!({ "key": "mining.pickaxe", "tier": 2, "instance": id });
    app.post("/v1/equipment/craft", body.clone(), Some(&token))
        .await
        .assert_problem(StatusCode::CONFLICT, "level_too_low");
    app.set_level(user, "mining", t2.level_req).await;
    let r = app.post("/v1/equipment/craft", body, Some(&token)).await;
    r.assert(StatusCode::OK);
    assert_eq!(r.instance(id)["tier"], 2);
    assert_eq!(r.instances("mining.pickaxe").len(), 1, "upgraded in place");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn station_jobs_finish_and_give_xp(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let furnace = app.craft_ready(&token, user, "mining.furnace").await;
    let recipe = rules().recipes[&key("mining.copper_bar")].clone();
    app.give(user, &[("mining.copper_ore", 3)]).await;
    let before = app.state(&token).await;
    let xp_before = before.body["state"]["categories"]["mining"]["xp"]
        .as_u64()
        .unwrap();
    let r = app
        .post(
            &format!("/v1/stations/{furnace}/jobs"),
            json!({ "recipe": "mining.copper_bar", "count": 3 }),
            Some(&token),
        )
        .await;
    r.assert(StatusCode::OK);
    assert_eq!(r.qty("mining.copper_ore"), 0, "inputs are prepaid");
    assert_eq!(r.instance(furnace)["queue"].as_array().unwrap().len(), 1);
    app.advance(i64::try_from(recipe.seconds * 3).unwrap());
    let after = app.state(&token).await;
    assert_eq!(after.qty("mining.copper_bar"), 3);
    assert!(
        after.body["state"]["categories"]["mining"]["xp"]
            .as_u64()
            .unwrap()
            > xp_before
    );
    assert_eq!(after.instance(furnace)["queue"], serde_json::json!([]));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn cancel_refunds_unstarted_units(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let furnace = app.craft_ready(&token, user, "mining.furnace").await;
    app.give(user, &[("mining.iron_ore", 5)]).await;
    let r = app
        .post(
            &format!("/v1/stations/{furnace}/jobs"),
            json!({ "recipe": "mining.iron_bar", "count": 5 }),
            Some(&token),
        )
        .await;
    r.assert(StatusCode::OK);
    let job = r.instance(furnace)["queue"][0]["id"].as_u64().unwrap();
    let r = app
        .send(
            Method::DELETE,
            &format!("/v1/stations/{furnace}/jobs/{job}"),
            None,
            &token,
        )
        .await;
    r.assert(StatusCode::OK);
    assert_eq!(
        r.qty("mining.iron_ore") + r.qty("mining.iron_bar"),
        5,
        "nothing lost"
    );
    app.send(
        Method::DELETE,
        &format!("/v1/stations/{furnace}/jobs/{job}"),
        None,
        &token,
    )
    .await
    .assert_problem(StatusCode::NOT_FOUND, "not_found");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn parallel_queues_never_overspend(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let furnace = app.craft_ready(&token, user, "mining.furnace").await;
    let slots = rules().equipment[&key("mining.furnace")]
        .tier(1)
        .unwrap()
        .queue_slots;
    let ore = u64::from(slots) + 2;
    app.give(user, &[("mining.copper_ore", ore)]).await;
    let results = app
        .parallel(
            12,
            Method::POST,
            &format!("/v1/stations/{furnace}/jobs"),
            Some(json!({ "recipe": "mining.copper_bar", "count": 1 })),
            &token,
            &[],
        )
        .await;
    let ok = results
        .iter()
        .filter(|r| r.status == StatusCode::OK)
        .count();
    assert_eq!(
        ok,
        usize::try_from(slots).unwrap(),
        "queue size bounds the accepted jobs"
    );
    for r in results.iter().filter(|r| r.status != StatusCode::OK) {
        assert_eq!(r.code(), "queue_full", "{}", r.body);
    }
    // No time passed: every accepted job is prepaid and still queued.
    let s = app.state(&token).await;
    let accepted = u64::try_from(ok).unwrap();
    assert_eq!(
        s.qty("mining.copper_ore"),
        ore - accepted,
        "inputs paid exactly once per job"
    );
    assert_eq!(
        s.instance(furnace)["queue"].as_array().unwrap().len(),
        ok,
        "every accepted job is queued"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn bad_input_is_rejected(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let furnace = app.craft_ready(&token, user, "mining.furnace").await;
    app.post(
        "/v1/equipment/craft",
        json!({ "key": "Not A Key", "tier": 1 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_key");
    app.post(
        "/v1/equipment/craft",
        json!({ "key": "nope.nothing", "tier": 1 }),
        Some(&token),
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    app.post(
        &format!("/v1/stations/{furnace}/jobs"),
        json!({ "recipe": "mining.copper_bar", "count": 0 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_quantity");
    app.post(
        "/v1/stations/99999/jobs",
        json!({ "recipe": "mining.copper_bar", "count": 1 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::NOT_FOUND, "not_found");
    app.post(
        "/v1/stations/abc/jobs",
        json!({ "recipe": "mining.copper_bar", "count": 1 }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::BAD_REQUEST, "invalid_path");
}
