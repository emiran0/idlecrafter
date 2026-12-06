//! Phase 6 done-when: the tutorial (main.001–015) is played and claimed through the API.
//! Every quest is met by the real action it counts. Helpers only top up crafting inputs and
//! energy; stats and quest state are never touched.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::test_support::{PASSWORD, Resp, TestApp, key, rules};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

struct Run<'a> {
    app: &'a TestApp,
    user: uuid::Uuid,
    token: String,
}

impl Run<'_> {
    /// Advances time and logs in again (access tokens last an hour).
    async fn wait(&mut self, secs: i64) {
        self.app.advance(secs);
        self.token = self
            .app
            .login("alice", PASSWORD)
            .await
            .token("access_token");
    }

    async fn state(&self) -> Resp {
        self.app.state(&self.token).await
    }

    async fn stat(&self, name: &str) -> u64 {
        self.state().await.body["state"]["stats"][name]
            .as_u64()
            .unwrap_or(0)
    }

    async fn post(&self, path: &str, body: Value) -> Resp {
        self.app.post(path, body, Some(&self.token)).await
    }

    async fn enable(&self, id: u64) {
        self.app
            .send(
                Method::PATCH,
                &format!("/v1/equipment/{id}"),
                Some(json!({ "enabled": true })),
                &self.token,
            )
            .await
            .assert(StatusCode::OK);
    }

    async fn open(&self) -> Vec<String> {
        let r = self.app.get("/v1/quests", &self.token).await;
        r.assert(StatusCode::OK);
        r.body["open"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["key"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Claims `quest`, which must be open and ready; returns the response.
    async fn claim(&self, quest: &str) -> Resp {
        let quests = self.app.get("/v1/quests", &self.token).await;
        let q = quests.body["open"]
            .as_array()
            .unwrap()
            .iter()
            .find(|q| q["key"] == quest)
            .cloned()
            .unwrap_or_else(|| panic!("{quest} not open: {}", quests.body));
        assert_eq!(q["ready"], true, "{quest} not ready: {q}");
        let r = self
            .post(&format!("/v1/quests/{quest}/claim"), json!({}))
            .await;
        r.assert(StatusCode::OK);
        r
    }

    async fn topup(&self, items: &[(&str, u64)]) {
        let s = self.state().await;
        let need: Vec<(&str, u64)> = items
            .iter()
            .filter_map(|(k, q)| q.checked_sub(s.qty(k)).filter(|n| *n > 0).map(|n| (*k, n)))
            .collect();
        if !need.is_empty() {
            self.app.give(self.user, &need).await;
        }
    }

    /// Fights forest/normal (topping up energy) until `wins` fights there were won.
    async fn win_forest(&self, wins: u64) {
        let stat = "cleared:forest:normal";
        let max_energy = rules().config.energy_max;
        for _ in 0..wins * 10 {
            if self.stat(stat).await >= wins {
                return;
            }
            self.app
                .edit_player(self.user, |s| s.energy = max_energy)
                .await;
            self.post(
                "/v1/combat/fights",
                json!({ "biome": "forest", "difficulty": "normal" }),
            )
            .await
            .assert(StatusCode::OK);
        }
        panic!("couldn't win {wins} forest fights");
    }

    async fn queue(&self, station: u64, recipe: &str, count: u64) {
        self.post(
            &format!("/v1/stations/{station}/jobs"),
            json!({ "recipe": recipe, "count": count }),
        )
        .await
        .assert(StatusCode::OK);
    }
}

fn recipe_secs(recipe: &str, count: u64) -> i64 {
    i64::try_from(rules().recipes[&key(recipe)].seconds * count).unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
#[allow(clippy::too_many_lines)] // one linear playthrough reads best in one place
async fn tutorial_end_to_end(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("alice").await;
    let mut run = Run {
        app: &app,
        user,
        token,
    };

    // Guards: a locked quest and an unfinished one can't be claimed.
    assert!(
        run.open()
            .await
            .contains(&"main.001_a_real_tool".to_owned())
    );
    run.post("/v1/quests/main.002_strike_the_rock/claim", json!({}))
        .await
        .assert_problem(StatusCode::CONFLICT, "quest_locked");
    run.post("/v1/quests/main.001_a_real_tool/claim", json!({}))
        .await
        .assert_problem(StatusCode::CONFLICT, "objective_incomplete");

    // 001: craft a pickaxe from the starting stone.
    let r = run
        .post(
            "/v1/equipment/craft",
            json!({ "key": "mining.pickaxe", "tier": 1 }),
        )
        .await;
    r.assert(StatusCode::OK);
    let pick = r.instances("mining.pickaxe")[0];
    run.wait(5).await;
    let gold = run.state().await.gold();
    let r = run.claim("main.001_a_real_tool").await;
    assert!(r.gold() > gold, "reward gold paid");
    run.post("/v1/quests/main.001_a_real_tool/claim", json!({}))
        .await
        .assert_problem(StatusCode::CONFLICT, "quest_already_claimed");
    assert!(
        run.open()
            .await
            .contains(&"main.002_strike_the_rock".to_owned()),
        "next quest opened"
    );

    // 002: produce stone.
    run.enable(pick).await;
    run.wait(600).await;
    run.claim("main.002_strike_the_rock").await;

    // 003: quick-sell stone.
    run.post(
        "/v1/inventory/sell",
        json!({ "item": "mining.stone", "qty": 10 }),
    )
    .await
    .assert(StatusCode::OK);
    run.claim("main.003_first_sale").await;

    // 004: produce copper ore.
    run.wait(1800).await;
    run.claim("main.004_copper_vein").await;

    // 005: a furnace.
    let furnace = app.craft_ready(&run.token, user, "mining.furnace").await;
    run.wait(1).await;
    run.claim("main.005_into_the_fire").await;

    // 006: smelt copper bars.
    run.topup(&[("mining.copper_ore", 5)]).await;
    run.queue(furnace, "mining.copper_bar", 5).await;
    run.wait(recipe_secs("mining.copper_bar", 5)).await;
    run.claim("main.006_bars_of_copper").await;

    // 007: a fishing rod.
    let rod = app.craft_ready(&run.token, user, "fishing.rod").await;
    run.wait(1).await;
    run.claim("main.007_cast_a_line").await;

    // 008: catch trout.
    run.enable(rod).await;
    run.wait(1800).await;
    run.claim("main.008_catch_of_the_day").await;

    // 009: a stove.
    let stove = app.craft_ready(&run.token, user, "cooking.stove").await;
    run.wait(1).await;
    run.claim("main.009_a_proper_kitchen").await;

    // 010: cook grilled trout.
    run.topup(&[("fishing.trout", 2)]).await;
    run.queue(stove, "cooking.grilled_trout", 2).await;
    run.wait(recipe_secs("cooking.grilled_trout", 2)).await;
    run.claim("main.010_first_meal").await;

    // 011: eat.
    run.post("/v1/items/cooking.grilled_trout/use", json!({ "qty": 1 }))
        .await
        .assert(StatusCode::OK);
    run.claim("main.011_eat_up").await;

    // 012: win a forest fight.
    run.win_forest(1).await;
    run.claim("main.012_first_blood").await;

    // 013: a copper sword.
    app.craft_ready(&run.token, user, "combat.copper_sword")
        .await;
    run.wait(1).await;
    run.claim("main.013_armed").await;

    // 014: cook wolf steaks.
    run.topup(&[("combat.wolf_meat", 3)]).await;
    run.queue(stove, "cooking.wolf_steak", 3).await;
    run.wait(recipe_secs("cooking.wolf_steak", 3)).await;
    run.claim("main.014_hunters_meal").await;

    // 015: clear the forest ten times.
    run.win_forest(10).await;
    let r = run.claim("main.015_clear_the_forest").await;
    for (item, qty) in &rules().quests[&key("main.015_clear_the_forest")]
        .rewards
        .items
    {
        assert!(r.qty(item.as_str()) >= *qty, "{item:?} reward");
    }

    // Every tutorial quest is claimed.
    let tutorial: Vec<String> = rules()
        .quests
        .iter()
        .filter(|(_, q)| q.group.as_str() == "tutorial")
        .map(|(k, _)| k.as_str().to_owned())
        .collect();
    assert_eq!(tutorial.len(), 15);
    let q = app.get("/v1/quests", &run.token).await;
    let claimed: Vec<&str> = q.body["claimed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["key"].as_str().unwrap())
        .collect();
    for t in &tutorial {
        assert!(claimed.contains(&t.as_str()), "{t} not claimed");
    }
    assert!(
        q.body["claimed"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["group"] == "tutorial" || c["group"].is_string())
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn quests_list_shows_progress(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, _) = app.player("alice").await;
    let r = app.get("/v1/quests", &token).await;
    r.assert(StatusCode::OK);
    let first = r.body["open"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["key"] == "main.001_a_real_tool")
        .cloned()
        .unwrap();
    assert_eq!(first["group"], "tutorial");
    assert_eq!(first["ready"], false);
    assert_eq!(first["goals"][0]["current"], 0);
    assert_eq!(first["goals"][0]["target"], 1);
    app.post("/v1/quests/Not%20A%20Key/claim", json!({}), Some(&token))
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_key");
    app.post("/v1/quests/nope.nothing/claim", json!({}), Some(&token))
        .await
        .assert_problem(StatusCode::NOT_FOUND, "unknown_content");
}
