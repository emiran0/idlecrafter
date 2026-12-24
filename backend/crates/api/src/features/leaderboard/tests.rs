//! Phase 6 done-when: leaderboard tie-breaks.

use axum::http::StatusCode;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::test_support::{TestApp, insert_user};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

fn t(secs: i64) -> OffsetDateTime {
    time::macros::datetime!(2026-06-01 00:00 UTC) + Duration::seconds(secs)
}

async fn ranked(
    pool: &db::PgPool,
    name: &str,
    id: Option<Uuid>,
    level: i64,
    xp: i64,
    at: OffsetDateTime,
) -> Uuid {
    let id = match id {
        Some(id) => {
            sqlx::query(
                "INSERT INTO users (id, username, email, password_hash, created_at)
                 VALUES ($1, $2, $3, 'x', now())",
            )
            .bind(id)
            .bind(name)
            .bind(format!("{name}@example.com"))
            .execute(pool)
            .await
            .unwrap();
            id
        }
        None => insert_user(pool, name).await,
    };
    sqlx::query("INSERT INTO player_rank (user_id, total_level, total_xp, reached_at) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(level)
        .bind(xp)
        .bind(at)
        .execute(pool)
        .await
        .unwrap();
    id
}

fn names(r: &crate::test_support::Resp) -> Vec<(String, i64)> {
    r.body["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["username"].as_str().unwrap().to_owned(),
                e["rank"].as_i64().unwrap(),
            )
        })
        .collect()
}

/// Level beats XP, XP beats time, earlier beats later; full ties share a rank and page by id.
async fn seed_board(pool: &db::PgPool) {
    ranked(pool, "lvl_low_xp_high", None, 10, 100, t(0)).await;
    ranked(pool, "xp_late", None, 10, 200, t(5)).await;
    ranked(pool, "top_level", None, 11, 0, t(9)).await;
    ranked(pool, "tie_a", Some(Uuid::from_u128(1)), 10, 200, t(1)).await;
    ranked(pool, "tie_b", Some(Uuid::from_u128(2)), 10, 200, t(1)).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn ordering_and_tie_breaks(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = app.register("viewer").await.token("access_token");
    seed_board(&app.pool).await;
    let r = app.get("/v1/leaderboard", &token).await;
    r.assert(StatusCode::OK);
    assert_eq!(
        names(&r),
        [
            ("top_level".into(), 1),
            ("tie_a".into(), 2),
            ("tie_b".into(), 2),
            ("xp_late".into(), 4),
            ("lvl_low_xp_high".into(), 5),
        ]
    );
    assert!(r.body["next_cursor"].is_null());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn pages_chain_with_exact_ranks(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = app.register("viewer").await.token("access_token");
    seed_board(&app.pool).await;
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let path = match &cursor {
            Some(c) => format!("/v1/leaderboard?limit=2&cursor={c}"),
            None => "/v1/leaderboard?limit=2".to_owned(),
        };
        let r = app.get(&path, &token).await;
        r.assert(StatusCode::OK);
        seen.extend(names(&r));
        match r.body["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_owned()),
            None => break,
        }
    }
    // Same as one big page: the tie straddling pages 1–2 keeps rank 2, the next is 4.
    assert_eq!(
        seen,
        [
            ("top_level".into(), 1),
            ("tie_a".into(), 2),
            ("tie_b".into(), 2),
            ("xp_late".into(), 4),
            ("lvl_low_xp_high".into(), 5),
        ]
    );
    app.get("/v1/leaderboard?cursor=garbage", &token)
        .await
        .assert_problem(StatusCode::BAD_REQUEST, "invalid_cursor");
    for bad in ["0", "101"] {
        app.get(&format!("/v1/leaderboard?limit={bad}"), &token)
            .await
            .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_limit");
    }
    app.get("/v1/leaderboard?limit=abc", &token)
        .await
        .assert_problem(StatusCode::BAD_REQUEST, "invalid_query");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn first_page_is_cached_briefly(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = app.register("viewer").await.token("access_token");
    seed_board(&app.pool).await;
    let before = names(&app.get("/v1/leaderboard", &token).await);
    ranked(&app.pool, "newcomer", None, 99, 0, t(0)).await;
    assert_eq!(
        names(&app.get("/v1/leaderboard", &token).await),
        before,
        "cached"
    );
    app.advance(30);
    let after = names(&app.get("/v1/leaderboard", &token).await);
    assert_eq!(after[0], ("newcomer".to_owned(), 1));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn my_rank_and_deleted_accounts(pool: db::PgPool) {
    let app = TestApp::new(pool);
    seed_board(&app.pool).await;
    let (token, _) = app.player("viewer").await;
    let me = app.get("/v1/leaderboard/me", &token).await;
    me.assert(StatusCode::OK);
    let board = app.get("/v1/leaderboard", &token).await;
    let mine = board.body["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["username"] == "viewer")
        .cloned()
        .unwrap();
    assert_eq!(me.body["rank"], mine["rank"]);
    assert_eq!(me.body["players"], 6);

    // What account deletion does: anonymise and drop the rank row (deleted accounts never
    // have one, so rank counts skip the `users` join).
    sqlx::query("UPDATE users SET deleted_at = now(), email = NULL, password_hash = NULL WHERE username = 'top_level'")
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM player_rank WHERE user_id = (SELECT id FROM users WHERE username = 'top_level')")
        .execute(&app.pool)
        .await
        .unwrap();
    app.advance(30);
    let board = app.get("/v1/leaderboard", &token).await;
    assert!(names(&board).iter().all(|(n, _)| n != "top_level"));
    assert_eq!(names(&board)[0].1, 1, "ranks close up");
}

/// Someone gaining XP between the board's queries must not push their own row down.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_player_is_never_ahead_of_themself(pool: db::PgPool) {
    let top = ranked(&pool, "top", None, 17, 1000, t(0)).await;
    let mut conn = db::snapshot(&pool).await.unwrap();
    let rows = db::leaderboard::page(&mut conn, None, 10).await.unwrap();
    sqlx::query("UPDATE player_rank SET total_xp = 2000 WHERE user_id = $1")
        .bind(top)
        .execute(&pool)
        .await
        .unwrap();
    let ahead = db::leaderboard::ahead_of(&mut conn, &rows[0].key())
        .await
        .unwrap();
    assert_eq!(ahead, 0);
}
