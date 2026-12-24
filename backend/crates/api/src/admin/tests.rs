//! Operator tooling (D47): sanctions are enforced, every write is audited, dry runs change
//! nothing, trade reversal conserves gold and goods and refuses shortfalls.

use axum::http::{Method, StatusCode};
use db::sanctions::Kind;
use domain::Gold;
use domain::actions::admin::Adjustment;
use domain::actions::market::InstanceSnapshot;
use serde_json::{Value, json};
use time::Duration;

use super::*;
use crate::test_support::{PASSWORD, TestApp, email, key};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

fn op() -> Operator {
    Operator::new("tester", "integration test").unwrap()
}

async fn audit_count(app: &TestApp, action: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
        .bind(action)
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

async fn trader(app: &TestApp, name: &str, gold: i64, stone: u64) -> (String, uuid::Uuid) {
    let (token, user) = app.player(name).await;
    app.verify(user).await;
    app.edit_player(user, |s| {
        s.gold = Gold::new(gold).unwrap();
        let have = s.qty(&key("mining.stone"));
        s.remove_item(&key("mining.stone"), have).unwrap();
        s.add_item(&key("mining.stone"), stone).unwrap();
    })
    .await;
    (token, user)
}

#[test]
fn operator_input_is_bounded() {
    assert!(Operator::new("", "a reason").is_err());
    assert!(Operator::new("me", "no").is_err());
    assert!(Operator::new("me", &"x".repeat(MAX_REASON_LEN + 1)).is_err());
    assert!(Operator::new("me", "bad\u{7}reason").is_err());
    let o = Operator::new(" me ", " fine reason ").unwrap();
    assert_eq!((o.name(), o.reason()), ("me", "fine reason"));
    assert!(o.request_id().starts_with("admin-"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn ban_blocks_sessions_refresh_and_login_until_lifted(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let r = app.register("banned").await;
    let token = r.token("access_token");
    let refresh = r.token("refresh_token");

    // Dry run: nothing happens.
    sanction_add(&app.state, &op(), "banned", Kind::Ban, None, false)
        .await
        .unwrap();
    app.get("/v1/me", &token).await.assert(StatusCode::OK);
    assert_eq!(audit_count(&app, "admin.sanction_add").await, 0);

    sanction_add(&app.state, &op(), "banned", Kind::Ban, None, true)
        .await
        .unwrap();
    assert_eq!(audit_count(&app, "admin.sanction_add").await, 1);
    app.get("/v1/me", &token)
        .await
        .assert_problem(StatusCode::UNAUTHORIZED, "unauthorized");
    app.post(
        "/v1/auth/refresh",
        json!({ "refresh_token": refresh }),
        None,
    )
    .await
    .assert(StatusCode::UNAUTHORIZED);
    app.login("banned", PASSWORD)
        .await
        .assert_problem(StatusCode::FORBIDDEN, "account_suspended");
    // A wrong password never reveals the ban.
    app.login("banned", "wrong password!")
        .await
        .assert_problem(StatusCode::UNAUTHORIZED, "invalid_credentials");

    sanction_lift(&app.state, &op(), "banned", Kind::Ban, true)
        .await
        .unwrap();
    let r = app.login(&email("banned"), PASSWORD).await;
    r.assert(StatusCode::OK);
    app.get("/v1/me", &r.token("access_token"))
        .await
        .assert(StatusCode::OK);
    assert!(
        sanction_lift(&app.state, &op(), "banned", Kind::Ban, true)
            .await
            .is_err(),
        "nothing left to lift"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn timed_sanctions_expire(pool: db::PgPool) {
    let app = TestApp::new(pool);
    app.register("brief").await;
    let until = app.state.clock.now() + Duration::hours(1);
    assert!(
        sanction_add(
            &app.state,
            &op(),
            "brief",
            Kind::Ban,
            Some(app.state.clock.now()),
            true
        )
        .await
        .is_err(),
        "the end must be in the future"
    );
    sanction_add(&app.state, &op(), "brief", Kind::Ban, Some(until), true)
        .await
        .unwrap();
    let audit: Value =
        sqlx::query_scalar("SELECT payload FROM audit_log WHERE action = 'admin.sanction_add'")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(audit["details"]["until"], "2027-01-01T13:00:00Z");
    let r = app.login("brief", PASSWORD).await;
    r.assert_problem(StatusCode::FORBIDDEN, "account_suspended");
    assert!(
        r.body["detail"]
            .as_str()
            .unwrap()
            .starts_with("until 2027-01-01T13:00:00")
    );
    app.advance(3601);
    app.login("brief", PASSWORD).await.assert(StatusCode::OK);
    let summary = user_summary(&app.state, "brief").await.unwrap();
    assert!(summary.active_sanctions.is_empty());
    let (_, all) = sanctions_of(&app.state, "brief").await.unwrap();
    assert_eq!(all.len(), 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn mute_blocks_sending_but_not_reading(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("loud").await;
    app.verify(user).await;
    crate::features::chat::service::send(&app.state, user, "hello")
        .await
        .unwrap();
    sanction_add(&app.state, &op(), "loud", Kind::Mute, None, true)
        .await
        .unwrap();
    let err = crate::features::chat::service::send(&app.state, user, "again")
        .await
        .unwrap_err();
    assert_eq!(err.code, "chat_muted");
    app.get("/v1/chat/history", &token)
        .await
        .assert(StatusCode::OK);
    // A mute doesn't sign anyone out.
    app.get("/v1/me", &token).await.assert(StatusCode::OK);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn market_freeze_blocks_list_buy_and_cancel(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (seller, _) = trader(&app, "seller", 0, 10).await;
    let (buyer, _) = trader(&app, "buyer", 1_000, 0).await;
    let body = json!({ "item": "mining.stone", "qty": 5, "unit_price": 3 });
    let r = app
        .post("/v1/market/listings", body.clone(), Some(&seller))
        .await;
    r.assert(StatusCode::OK);
    let id = r.body["listing"]["id"].as_str().unwrap().to_owned();

    sanction_add(&app.state, &op(), "seller", Kind::MarketFreeze, None, true)
        .await
        .unwrap();
    sanction_add(&app.state, &op(), "buyer", Kind::MarketFreeze, None, true)
        .await
        .unwrap();
    app.post("/v1/market/listings", body, Some(&seller))
        .await
        .assert_problem(StatusCode::FORBIDDEN, "market_frozen");
    app.send(
        Method::DELETE,
        &format!("/v1/market/listings/{id}"),
        None,
        &seller,
    )
    .await
    .assert_problem(StatusCode::FORBIDDEN, "market_frozen");
    app.post(
        &format!("/v1/market/listings/{id}/buy"),
        json!({ "qty": 1 }),
        Some(&buyer),
    )
    .await
    .assert_problem(StatusCode::FORBIDDEN, "market_frozen");
    // Play goes on.
    app.state(&seller).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_sessions_signs_out_every_device(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let a = app.register("multi").await.token("access_token");
    let b = app.login("multi", PASSWORD).await.token("access_token");
    let (_, n) = revoke_sessions(&app.state, &op(), "multi", true)
        .await
        .unwrap();
    assert_eq!(n, 2);
    for t in [a, b] {
        app.get("/v1/me", &t).await.assert(StatusCode::UNAUTHORIZED);
    }
    assert_eq!(audit_count(&app, "admin.sessions_revoke").await, 1);
    assert!(
        revoke_sessions(&app.state, &op(), "nobody_here", true)
            .await
            .is_err()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn grants_and_revocations_are_atomic_and_audited(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = trader(&app, "lucky", 10, 0).await;
    let grant = Adjustment {
        gold_in: Gold::new(90).unwrap(),
        give: [(key("mining.stone"), 7)].into_iter().collect(),
        ..Adjustment::default()
    };
    // By id as well as by name.
    adjust(&app.state, &op(), &user.to_string(), grant.clone(), false)
        .await
        .unwrap();
    assert_eq!(app.state(&token).await.gold(), 10, "dry run");
    let (_, events) = adjust(&app.state, &op(), "lucky", grant, true)
        .await
        .unwrap();
    assert_eq!(domain::Ledger::of(&events).gold, 90);
    let r = app.state(&token).await;
    assert_eq!((r.gold(), r.qty("mining.stone")), (100, 7));

    let too_much = Adjustment {
        gold_out: Gold::new(50).unwrap(),
        take: [(key("mining.stone"), 8)].into_iter().collect(),
        ..Adjustment::default()
    };
    let err = adjust(&app.state, &op(), "lucky", too_much, true)
        .await
        .unwrap_err();
    assert_eq!(err.code, "insufficient_items");
    let r = app.state(&token).await;
    assert_eq!((r.gold(), r.qty("mining.stone")), (100, 7), "unchanged");
    let unknown = Adjustment {
        give: [(key("no.such_item"), 1)].into_iter().collect(),
        ..Adjustment::default()
    };
    assert_eq!(
        adjust(&app.state, &op(), "lucky", unknown, true)
            .await
            .unwrap_err()
            .code,
        "unknown_content"
    );
    assert_eq!(audit_count(&app, "admin.adjust").await, 1);
    let payload: Value =
        sqlx::query_scalar("SELECT payload FROM audit_log WHERE action = 'admin.adjust'")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(payload["operator"], "tester");
    assert_eq!(payload["reason"], "integration test");
}

/// Lists 4 stone at 25 from `seller`, `buyer` buys them. Returns the trade id.
async fn sell_stone(app: &TestApp, seller: &str, buyer: &str) -> uuid::Uuid {
    let r = app
        .post(
            "/v1/market/listings",
            json!({ "item": "mining.stone", "qty": 4, "unit_price": 25 }),
            Some(seller),
        )
        .await;
    r.assert(StatusCode::OK);
    let id = r.body["listing"]["id"].as_str().unwrap().to_owned();
    let r = app
        .post(
            &format!("/v1/market/listings/{id}/buy"),
            json!({ "qty": 4 }),
            Some(buyer),
        )
        .await;
    r.assert(StatusCode::OK);
    r.body["trade"]["id"].as_str().unwrap().parse().unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reversing_a_trade_restores_both_sides(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (seller, _) = trader(&app, "seller", 0, 4).await;
    let (buyer, _) = trader(&app, "buyer", 1_000, 0).await;
    let trade_id = sell_stone(&app, &seller, &buyer).await;
    // The seller collects the proceeds at their next request.
    let paid = app.state(&seller).await.gold();
    assert!(paid > 0 && paid < 100, "proceeds after the fee");

    // Dry run reports the outcome and changes nothing.
    let preview = reverse_trade(&app.state, &op(), trade_id, false)
        .await
        .unwrap();
    assert_eq!(preview.buyer_refund.get(), 100);
    assert_eq!(preview.seller_clawback.get(), paid);
    assert_eq!(app.state(&buyer).await.gold(), 900);

    reverse_trade(&app.state, &op(), trade_id, true)
        .await
        .unwrap();
    let b = app.state(&buyer).await;
    assert_eq!((b.gold(), b.qty("mining.stone")), (1_000, 0));
    let s = app.state(&seller).await;
    assert_eq!((s.gold(), s.qty("mining.stone")), (0, 4));
    assert_eq!(audit_count(&app, "admin.trade_reverse").await, 2);
    assert_eq!(
        reverse_trade(&app.state, &op(), trade_id, true)
            .await
            .unwrap_err()
            .code,
        "already_reversed"
    );
    assert!(
        trade(&app.state, trade_id)
            .await
            .unwrap()
            .reversed_at
            .is_some()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reversal_before_payout_voids_it(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (seller, seller_id) = trader(&app, "seller", 0, 4).await;
    let (buyer, _) = trader(&app, "buyer", 1_000, 0).await;
    let trade_id = sell_stone(&app, &seller, &buyer).await;
    // Make the seller's collection fail (gold at the cap overflows), so it stays unpaid.
    app.edit_player(seller_id, |s| s.gold = Gold::new(i64::MAX).unwrap())
        .await;
    let r = reverse_trade(&app.state, &op(), trade_id, true)
        .await
        .unwrap();
    assert_eq!(r.seller_clawback, Gold::ZERO);
    let s = app.state(&seller).await;
    assert_eq!(s.gold(), i64::MAX, "never paid, nothing taken");
    assert_eq!(s.qty("mining.stone"), 4);
    assert_eq!(app.state(&buyer).await.gold(), 1_000);
    assert!(
        trade(&app.state, trade_id)
            .await
            .unwrap()
            .paid_out_at
            .is_some()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reversal_refuses_a_shortfall_without_change(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (seller, seller_id) = trader(&app, "seller", 0, 4).await;
    let (buyer, buyer_id) = trader(&app, "buyer", 1_000, 0).await;
    let trade_id = sell_stone(&app, &seller, &buyer).await;
    app.state(&seller).await;
    // The buyer used one stone.
    app.edit_player(buyer_id, |s| {
        s.remove_item(&key("mining.stone"), 1).unwrap();
    })
    .await;
    let err = reverse_trade(&app.state, &op(), trade_id, true)
        .await
        .unwrap_err();
    assert_eq!(err.code, "insufficient_items");
    assert!(err.detail.unwrap().starts_with("buyer:"));
    assert_eq!(app.state(&buyer).await.qty("mining.stone"), 3);
    assert!(
        trade(&app.state, trade_id)
            .await
            .unwrap()
            .reversed_at
            .is_none()
    );

    // The seller spent the proceeds.
    app.give(buyer_id, &[("mining.stone", 1)]).await;
    app.edit_player(seller_id, |s| s.gold = Gold::ZERO).await;
    let err = reverse_trade(&app.state, &op(), trade_id, true)
        .await
        .unwrap_err();
    assert_eq!(err.code, "insufficient_gold");
    assert!(err.detail.unwrap().starts_with("seller:"));
    assert_eq!(
        app.state(&buyer).await.gold(),
        900,
        "buyer side rolled back"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reversing_an_instance_trade_moves_it_back(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (alice, alice_id) = trader(&app, "alice", 0, 0).await;
    let (bob, _) = trader(&app, "bob", 1_000, 0).await;
    let sword = app
        .craft_ready(&alice, alice_id, "combat.copper_sword")
        .await;
    let before = app
        .state(&alice)
        .await
        .instances("combat.copper_sword")
        .len();
    let r = app
        .post(
            "/v1/market/listings",
            json!({ "instance": sword, "unit_price": 200 }),
            Some(&alice),
        )
        .await;
    r.assert(StatusCode::OK);
    let id = r.body["listing"]["id"].as_str().unwrap().to_owned();
    let r = app
        .post(
            &format!("/v1/market/listings/{id}/buy"),
            json!({ "qty": 1 }),
            Some(&bob),
        )
        .await;
    r.assert(StatusCode::OK);
    let trade_id: uuid::Uuid = r.body["trade"]["id"].as_str().unwrap().parse().unwrap();
    let bobs = r.instances("combat.copper_sword");
    assert_eq!(bobs.len(), 1);
    app.state(&alice).await;

    // Equipped, it can't be taken back.
    app.post(
        &format!("/v1/equipment/{}/equip", bobs[0]),
        json!({}),
        Some(&bob),
    )
    .await
    .assert(StatusCode::OK);
    assert_eq!(
        reverse_trade(&app.state, &op(), trade_id, true)
            .await
            .unwrap_err()
            .code,
        "instance_in_use"
    );
    app.post(
        &format!("/v1/equipment/{}/unequip", bobs[0]),
        json!({}),
        Some(&bob),
    )
    .await
    .assert(StatusCode::OK);
    reverse_trade(&app.state, &op(), trade_id, true)
        .await
        .unwrap();
    let b = app.state(&bob).await;
    assert_eq!(b.instances("combat.copper_sword"), Vec::<u64>::new());
    assert_eq!(b.gold(), 1_000);
    let a = app.state(&alice).await;
    assert_eq!(a.instances("combat.copper_sword").len(), before);
    assert_eq!(a.gold(), 0);
    let snap: InstanceSnapshot =
        serde_json::from_value(trade(&app.state, trade_id).await.unwrap().instance.unwrap())
            .unwrap();
    assert_eq!(snap.equipment, key("combat.copper_sword"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reports_are_listed_and_closed(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (_, author) = app.player("author").await;
    app.verify(author).await;
    let (reporter, reporter_id) = app.player("reporter").await;
    app.verify(reporter_id).await;
    let msg = crate::features::chat::service::send(&app.state, author, "rude words")
        .await
        .unwrap();
    app.post(
        "/v1/chat/reports",
        json!({ "message_id": msg, "reason": "abuse", "note": "please look" }),
        Some(&reporter),
    )
    .await
    .assert(StatusCode::CREATED);

    let open = list_reports(&app.state, "open", None, 50).await.unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(
        (open[0].author.as_str(), open[0].body.as_str()),
        ("author", "rude words")
    );
    assert_eq!(
        report(&app.state, open[0].id).await.unwrap().reporter,
        "reporter"
    );
    assert!(list_reports(&app.state, "bogus", None, 50).await.is_err());

    close_reports(
        &app.state,
        &op(),
        msg,
        ReportResolution::MessageDeleted,
        true,
    )
    .await
    .unwrap();
    assert!(
        list_reports(&app.state, "open", None, 50)
            .await
            .unwrap()
            .is_empty()
    );
    let closed = list_reports(&app.state, "closed", None, 50).await.unwrap();
    assert_eq!(closed[0].resolution.as_deref(), Some("message_deleted"));
    assert!(closed[0].message_deleted);
    let removed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox WHERE topic = 'chat' AND payload->>'kind' = 'removed'",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(removed, 1);
    assert_eq!(
        close_reports(&app.state, &op(), msg, ReportResolution::Dismissed, true)
            .await
            .unwrap_err()
            .code,
        "report_not_found"
    );
    assert_eq!(
        ReportResolution::parse("message-deleted"),
        Some(ReportResolution::MessageDeleted)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn mail_test_goes_through_the_mailer(pool: db::PgPool) {
    let app = TestApp::new(pool);
    mail_test(&app.state, &op(), "ops@example.com")
        .await
        .unwrap();
    assert_eq!(app.mailer.tests(), ["ops@example.com"]);
    assert_eq!(app.mailer.sent().len(), 0, "not a code");
    assert!(mail_test(&app.state, &op(), "not an email").await.is_err());
    let payload: Value =
        sqlx::query_scalar("SELECT payload FROM audit_log WHERE action = 'admin.mail_test'")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert!(
        !payload.to_string().contains("ops@example.com"),
        "address not stored"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_ban_also_refuses_websocket_tickets(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (token, user) = app.player("socketeer").await;
    let ticket = app.ticket(&token).await;
    // A ban written without revoking sessions (defence in depth: the ticket check itself).
    db::sanctions::insert(
        &mut app.pool.acquire().await.unwrap(),
        &db::sanctions::NewSanction {
            id: uuid::Uuid::now_v7(),
            user_id: user,
            kind: Kind::Ban,
            reason: "test",
            until: None,
            created_by: "tester",
            at: app.state.clock.now(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        crate::features::realtime::service::open(&app.state, &ticket)
            .await
            .err()
            .map(|e| e.code),
        Some("unauthorized")
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reversing_with_a_deleted_seller_keeps_them_off_the_leaderboard(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (seller, seller_id) = trader(&app, "leaver", 0, 4).await;
    let (buyer, _) = trader(&app, "stayer", 1_000, 0).await;
    let trade_id = sell_stone(&app, &seller, &buyer).await;
    app.state(&seller).await; // collects the proceeds
    app.send(
        Method::DELETE,
        "/v1/me",
        Some(json!({ "password": PASSWORD })),
        &seller,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    reverse_trade(&app.state, &op(), trade_id, true)
        .await
        .unwrap();
    assert_eq!(app.state(&buyer).await.gold(), 1_000);
    let ranked: i64 = sqlx::query_scalar("SELECT count(*) FROM player_rank WHERE user_id = $1")
        .bind(seller_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(ranked, 0);
    let me = app.get("/v1/leaderboard/me", &buyer).await;
    me.assert(StatusCode::OK);
    assert_eq!(me.body["players"], 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn report_paging_never_skips_reports_at_the_same_instant(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let (_, author) = app.player("author").await;
    app.verify(author).await;
    let msg = crate::features::chat::service::send(&app.state, author, "spam spam")
        .await
        .unwrap();
    for name in ["rep_a", "rep_b", "rep_c"] {
        let (token, id) = app.player(name).await;
        app.verify(id).await;
        app.post(
            "/v1/chat/reports",
            json!({ "message_id": msg, "reason": "spam" }),
            Some(&token),
        )
        .await
        .assert(StatusCode::CREATED);
    }
    // The fake clock doesn't move: all three share one `created_at`.
    let mut seen = Vec::new();
    let mut after = None;
    loop {
        let page = list_reports(&app.state, "open", after, 1).await.unwrap();
        let Some(r) = page.first() else { break };
        seen.push(r.reporter.clone());
        after = Some(r.id);
    }
    seen.sort();
    assert_eq!(seen, ["rep_a", "rep_b", "rep_c"]);
}
