//! Phase 7 done-when: 20 parallel buyers against a 10-unit listing sell exactly 10; market
//! flows conserve gold (minus fees) and items. Engine-level conservation is the
//! `market_conserves` property test in `domain`.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::test_support::{PASSWORD, Resp, TestApp, key, rules};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

/// A verified player with `gold` and `stone`.
async fn trader(app: &TestApp, name: &str, gold: i64, stone: u64) -> (String, uuid::Uuid) {
    let (token, user) = app.player(name).await;
    app.verify(user).await;
    app.edit_player(user, |s| {
        s.gold = domain::Gold::new(gold).unwrap();
        let have = s.qty(&key("mining.stone"));
        s.remove_item(&key("mining.stone"), have).unwrap();
        s.add_item(&key("mining.stone"), stone).unwrap();
    })
    .await;
    (token, user)
}

async fn list(app: &TestApp, token: &str, item: &str, qty: u64, price: i64) -> Resp {
    app.post(
        "/v1/market/listings",
        json!({ "item": item, "qty": qty, "unit_price": price }),
        Some(token),
    )
    .await
}

fn listing_id(r: &Resp) -> String {
    r.body["listing"]["id"]
        .as_str()
        .expect("listing id")
        .to_owned()
}

async fn buy(app: &TestApp, token: &str, id: &str, qty: u64) -> Resp {
    app.post(
        &format!("/v1/market/listings/{id}/buy"),
        json!({ "qty": qty }),
        Some(token),
    )
    .await
}

fn fee(total: i64) -> i64 {
    domain::actions::market::fee(&rules(), domain::Gold::new(total).unwrap())
        .unwrap()
        .get()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn twenty_buyers_ten_units(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (seller, seller_id) = trader(&app, "seller", 0, 10).await;
    let r = list(&app, &seller, "mining.stone", 10, 5).await;
    r.assert(StatusCode::OK);
    assert_eq!(r.qty("mining.stone"), 0, "escrowed");
    let id = listing_id(&r);

    let mut buyers = Vec::new();
    for i in 0..20 {
        buyers.push(trader(&app, &format!("buyer_{i}"), 100, 0).await);
    }
    let tasks: Vec<_> = buyers
        .iter()
        .map(|(t, _)| {
            app.spawn_call(
                Method::POST,
                &format!("/v1/market/listings/{id}/buy"),
                Some(json!({ "qty": 1 })),
                t,
            )
        })
        .collect();
    let mut results = Vec::new();
    for t in tasks {
        results.push(t.await.unwrap());
    }
    let ok = results
        .iter()
        .filter(|r| r.status == StatusCode::OK)
        .count();
    assert_eq!(ok, 10, "exactly the stock sells");
    for r in results.iter().filter(|r| r.status != StatusCode::OK) {
        assert!(
            ["listing_unavailable", "insufficient_quantity"].contains(&r.code()),
            "{}",
            r.body
        );
    }
    // Buyers: 10 stone in total, 5 gold each.
    let mut stone = 0;
    for (t, _) in &buyers {
        let s = app.state(t).await;
        stone += s.qty("mining.stone");
        assert!(s.gold() == 100 || s.gold() == 95, "{}", s.gold());
    }
    assert_eq!(stone, 10);
    let status: String =
        sqlx::query_scalar("SELECT status FROM market_listings WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(status, "sold_out");
    // The seller collects 50 − fees once, at the next request.
    let proceeds: i64 = (0..10).map(|_| 5 - fee(5)).sum();
    assert_eq!(app.state(&seller).await.gold(), proceeds);
    assert_eq!(app.state(&seller).await.gold(), proceeds, "paid once");
    let unpaid: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM market_trades WHERE seller_id = $1 AND paid_out_at IS NULL",
    )
    .bind(seller_id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(unpaid, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn partial_buys_fees_and_payout(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, _) = trader(&app, "alice", 0, 50).await;
    let (bob, _) = trader(&app, "bob", 10_000, 0).await;
    let id = listing_id(&list(&app, &alice, "mining.stone", 40, 100).await);
    let r = buy(&app, &bob, &id, 15).await;
    r.assert(StatusCode::OK);
    assert_eq!(r.body["trade"]["total"], 1500);
    assert_eq!(r.body["trade"]["fee"], fee(1500));
    assert_eq!(r.gold(), 10_000 - 1500);
    assert_eq!(r.qty("mining.stone"), 15);
    buy(&app, &bob, &id, 26)
        .await
        .assert_problem(StatusCode::CONFLICT, "insufficient_quantity");
    buy(&app, &bob, &id, 0)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_quantity");
    let me = app.get("/v1/market/me", &alice).await;
    me.assert(StatusCode::OK);
    assert_eq!(me.body["listings"][0]["qty_remaining"], 25);
    assert_eq!(me.body["trades"][0]["role"], "seller");
    assert_eq!(
        me.body["trades"][0]["paid_out"], true,
        "collected by /market/me"
    );
    assert_eq!(app.state(&alice).await.gold(), 1500 - fee(1500));
    // Conservation across both players and the escrow (only fees leave).
    let a = app.state(&alice).await;
    let b = app.state(&bob).await;
    assert_eq!(a.qty("mining.stone") + b.qty("mining.stone") + 25, 50);
    assert_eq!(a.gold() + b.gold() + fee(1500), 10_000);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn cancel_and_expiry_return_the_escrow(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, _) = trader(&app, "alice", 0, 30).await;
    let (bob, _) = trader(&app, "bob", 10_000, 0).await;
    let first = listing_id(&list(&app, &alice, "mining.stone", 10, 3).await);
    let second = listing_id(&list(&app, &alice, "mining.stone", 10, 4).await);
    app.send(
        Method::DELETE,
        &format!("/v1/market/listings/{first}"),
        None,
        &bob,
    )
    .await
    .assert_problem(StatusCode::NOT_FOUND, "listing_not_found");
    let r = app
        .send(
            Method::DELETE,
            &format!("/v1/market/listings/{first}"),
            None,
            &alice,
        )
        .await;
    r.assert(StatusCode::OK);
    assert_eq!(r.qty("mining.stone"), 20, "cancel returns at once");
    app.send(
        Method::DELETE,
        &format!("/v1/market/listings/{first}"),
        None,
        &alice,
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "listing_unavailable");
    buy(&app, &bob, &first, 1)
        .await
        .assert_problem(StatusCode::CONFLICT, "listing_unavailable");

    // Expiry: hidden from browsing, unbuyable, and back with the seller's next request.
    app.advance(i64::try_from(rules().config.market.listing_secs).unwrap());
    let alice = app.login("alice", PASSWORD).await.token("access_token");
    let bob = app.login("bob", PASSWORD).await.token("access_token");
    let page = app.get("/v1/market/listings", &bob).await;
    assert_eq!(page.body["listings"], json!([]));
    buy(&app, &bob, &second, 1)
        .await
        .assert_problem(StatusCode::CONFLICT, "listing_unavailable");
    assert_eq!(app.state(&alice).await.qty("mining.stone"), 30);
    assert_eq!(
        app.state(&alice).await.qty("mining.stone"),
        30,
        "returned once"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn instances_trade_when_idle(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, alice_id) = trader(&app, "alice", 0, 0).await;
    let (bob, _) = trader(&app, "bob", 1_000, 0).await;
    let sword = app
        .craft_ready(&alice, alice_id, "combat.copper_sword")
        .await;
    app.post(
        &format!("/v1/equipment/{sword}/equip"),
        json!({}),
        Some(&alice),
    )
    .await
    .assert(StatusCode::OK);
    let body = json!({ "instance": sword, "unit_price": 200 });
    app.post("/v1/market/listings", body.clone(), Some(&alice))
        .await
        .assert_problem(StatusCode::CONFLICT, "instance_in_use");
    app.post(
        &format!("/v1/equipment/{sword}/unequip"),
        json!({}),
        Some(&alice),
    )
    .await
    .assert(StatusCode::OK);
    let r = app.post("/v1/market/listings", body, Some(&alice)).await;
    r.assert(StatusCode::OK);
    assert_eq!(r.instances("combat.copper_sword"), Vec::<u64>::new());
    assert_eq!(
        r.body["listing"]["instance"]["equipment"],
        "combat.copper_sword"
    );
    let id = listing_id(&r);
    buy(&app, &bob, &id, 2)
        .await
        .assert_problem(StatusCode::CONFLICT, "insufficient_quantity");
    let r = buy(&app, &bob, &id, 1).await;
    r.assert(StatusCode::OK);
    let got = r.instances("combat.copper_sword");
    assert_eq!(got.len(), 1);
    app.post(
        &format!("/v1/equipment/{}/equip", got[0]),
        json!({}),
        Some(&bob),
    )
    .await
    .assert(StatusCode::OK);
}

/// Only combat equipment is for sale (D64): tools and stations are refused.
#[sqlx::test(migrator = "MIGRATOR")]
async fn tools_and_stations_cant_be_listed(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, alice_id) = trader(&app, "alice", 0, 0).await;
    for key in ["mining.pickaxe", "mining.furnace"] {
        let id = app.craft_ready(&alice, alice_id, key).await;
        app.post(
            "/v1/market/listings",
            json!({ "instance": id, "unit_price": 200 }),
            Some(&alice),
        )
        .await
        .assert_problem(StatusCode::CONFLICT, "untradable");
        assert_eq!(app.state(&alice).await.instances(key), vec![id]);
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn rules_are_enforced(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, alice_id) = trader(&app, "alice", 100, 20).await;
    let untradable = rules()
        .items
        .iter()
        .find(|(_, i)| i.untradable)
        .map(|(k, _)| k.as_str().to_owned())
        .unwrap();
    app.give(alice_id, &[(untradable.as_str(), 1)]).await;
    list(&app, &alice, &untradable, 1, 5)
        .await
        .assert_problem(StatusCode::CONFLICT, "untradable");
    list(&app, &alice, "mining.stone", 1, 0)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "price_out_of_range");
    let max = rules().config.market.max_unit_price.get();
    list(&app, &alice, "mining.stone", 1, max + 1)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "price_out_of_range");
    list(&app, &alice, "mining.stone", 0, 5)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_quantity");
    list(&app, &alice, "mining.stone", 21, 5)
        .await
        .assert_problem(StatusCode::CONFLICT, "insufficient_items");
    app.post(
        "/v1/market/listings",
        json!({ "unit_price": 5 }),
        Some(&alice),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_listing");
    let id = listing_id(&list(&app, &alice, "mining.stone", 5, 5).await);
    buy(&app, &alice, &id, 1)
        .await
        .assert_problem(StatusCode::CONFLICT, "cannot_buy_own");
    buy(&app, &alice, "00000000-0000-0000-0000-000000000000", 1)
        .await
        .assert_problem(StatusCode::NOT_FOUND, "listing_not_found");

    // Unverified accounts can browse but not trade (D22).
    let (carol, _) = app.player("carol").await;
    app.get("/v1/market/listings", &carol)
        .await
        .assert(StatusCode::OK);
    buy(&app, &carol, &id, 1)
        .await
        .assert_problem(StatusCode::FORBIDDEN, "email_not_verified");
    list(&app, &carol, "mining.stone", 1, 5)
        .await
        .assert_problem(StatusCode::FORBIDDEN, "email_not_verified");
    // Not enough gold.
    let (dave, _) = trader(&app, "dave", 4, 0).await;
    buy(&app, &dave, &id, 1)
        .await
        .assert_problem(StatusCode::CONFLICT, "insufficient_gold");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn retried_buys_happen_once(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, _) = trader(&app, "alice", 0, 10).await;
    let (bob, _) = trader(&app, "bob", 100, 0).await;
    let id = listing_id(&list(&app, &alice, "mining.stone", 10, 2).await);
    let idem = uuid::Uuid::now_v7().to_string();
    let headers = [("idempotency-key", idem.as_str())];
    let path = format!("/v1/market/listings/{id}/buy");
    let call = || {
        app.call(
            Method::POST,
            &path,
            Some(json!({ "qty": 3 })),
            Some(&bob),
            crate::test_support::IP,
            &headers,
        )
    };
    let a = call().await;
    a.assert(StatusCode::OK);
    let b = call().await;
    assert_eq!(a.body, b.body);
    assert_eq!(app.state(&bob).await.qty("mining.stone"), 3);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn browsing_paging_and_history(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, alice_id) = trader(&app, "alice", 0, 100).await;
    let (bob, _) = trader(&app, "bob", 100_000, 0).await;
    app.give(alice_id, &[("mining.copper_ore", 10)]).await;
    for price in [7, 3, 5] {
        list(&app, &alice, "mining.stone", 10, price)
            .await
            .assert(StatusCode::OK);
    }
    list(&app, &alice, "mining.copper_ore", 10, 1)
        .await
        .assert(StatusCode::OK);
    // Cheapest first, filtered, paged.
    let mut prices = Vec::new();
    let mut path = "/v1/market/listings?item=mining.stone&limit=2".to_owned();
    loop {
        let r = app.get(&path, &bob).await;
        r.assert(StatusCode::OK);
        prices.extend(
            r.body["listings"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l["unit_price"].as_i64().unwrap()),
        );
        match r.body["next_cursor"].as_str() {
            Some(c) => path = format!("/v1/market/listings?item=mining.stone&limit=2&cursor={c}"),
            None => break,
        }
    }
    assert_eq!(prices, [3, 5, 7]);
    app.get("/v1/market/listings?cursor=nope", &bob)
        .await
        .assert_problem(StatusCode::BAD_REQUEST, "invalid_cursor");
    app.get("/v1/market/listings?limit=0", &bob)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_limit");

    // History: two trades today.
    let page = app.get("/v1/market/listings?item=mining.stone", &bob).await;
    let ids: Vec<String> = page.body["listings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["id"].as_str().unwrap().to_owned())
        .collect();
    buy(&app, &bob, &ids[0], 4).await.assert(StatusCode::OK); // 4 × 3
    buy(&app, &bob, &ids[1], 2).await.assert(StatusCode::OK); // 2 × 5
    let h = app.get("/v1/market/history?item=mining.stone", &bob).await;
    h.assert(StatusCode::OK);
    let day: &Value = &h.body["days"][0];
    assert_eq!(day["volume"], 6);
    assert_eq!(day["min_price"], 3);
    assert_eq!(day["max_price"], 5);
    assert_eq!(day["avg_price"], (4 * 3 + 2 * 5) / 6);
    app.get(
        "/v1/market/history?item=mining.stone&from=2027-01-01T00:00:00Z&to=2027-06-01T00:00:00Z",
        &bob,
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_range");
    app.get("/v1/market/history?item=mining.stone&from=yesterday", &bob)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_time");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleting_an_account_cancels_its_listings(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, _) = trader(&app, "alice", 0, 10).await;
    let (bob, _) = trader(&app, "bob", 100, 0).await;
    let id = listing_id(&list(&app, &alice, "mining.stone", 10, 2).await);
    app.call(
        Method::DELETE,
        "/v1/me",
        Some(json!({ "password": PASSWORD })),
        Some(&alice),
        crate::test_support::IP,
        &[],
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    buy(&app, &bob, &id, 1)
        .await
        .assert_problem(StatusCode::CONFLICT, "listing_unavailable");
    let page = app.get("/v1/market/listings", &bob).await;
    assert_eq!(page.body["listings"], json!([]));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn undeliverable_escrow_never_blocks_payouts(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, alice_id) = trader(&app, "alice", 0, 10).await;
    let (bob, _) = trader(&app, "bob", 1_000, 0).await;
    let id = listing_id(&list(&app, &alice, "mining.stone", 10, 10).await);
    buy(&app, &bob, &id, 5).await.assert(StatusCode::OK);
    // An expired instance listing whose equipment is no longer in content.
    sqlx::query(
        "INSERT INTO market_listings (id, seller_id, item_key, instance, qty_total, qty_remaining,
                                      unit_price, status, created_at, expires_at)
         VALUES ($1, $2, 'gone.thing', '{\"equipment\":\"gone.thing\",\"tier\":1,\"upgrade_level\":0}',
                 1, 1, 5, 'expired', now(), now())",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(alice_id)
    .execute(&app.pool)
    .await
    .unwrap();
    assert_eq!(
        app.state(&alice).await.gold(),
        50 - fee(50),
        "proceeds still arrive"
    );
    let held: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM market_listings WHERE item_key = 'gone.thing' AND NOT escrow_returned",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(held, 1, "the undeliverable instance stays pending");
}
