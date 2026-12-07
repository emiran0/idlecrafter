use axum::http::{Method, StatusCode, header};

use crate::test_support::{ASSET_BASE, IP, TestApp};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

#[sqlx::test(migrator = "MIGRATOR")]
async fn content_bundle_with_etag(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = app.register("alice").await.token("access_token");
    let r = app.get("/v1/content", &token).await;
    r.assert(StatusCode::OK);
    let etag = r.headers[header::ETAG].to_str().unwrap().to_owned();
    assert!(etag.starts_with('"') && etag.len() > 2);
    assert!(r.body["version"].is_string());
    // Enough to show "can craft" lists (recipes, equipment with craft costs, items), what
    // producers make, and what meals restore.
    for kind in [
        "recipe",
        "equipment",
        "item",
        "category",
        "quest",
        "producer",
        "consumable",
    ] {
        assert!(
            !r.body["entries"][kind].as_array().unwrap().is_empty(),
            "{kind}"
        );
    }
    assert!(r.body["config"]["starting_kit"].is_object());
    let icon = r.body["icons"]["mining.stone"].as_str().unwrap();
    assert!(
        icon.starts_with(ASSET_BASE)
            && std::path::Path::new(icon)
                .extension()
                .is_some_and(|e| e == "png")
    );

    let cached = app
        .call(
            Method::GET,
            "/v1/content",
            None,
            Some(&token),
            IP,
            &[("if-none-match", &etag)],
        )
        .await;
    cached.assert(StatusCode::NOT_MODIFIED);
    let weak = format!("W/{etag}");
    app.call(
        Method::GET,
        "/v1/content",
        None,
        Some(&token),
        IP,
        &[("if-none-match", &weak)],
    )
    .await
    .assert(StatusCode::NOT_MODIFIED);
    let stale = app
        .call(
            Method::GET,
            "/v1/content",
            None,
            Some(&token),
            IP,
            &[("if-none-match", "\"old\"")],
        )
        .await;
    stale.assert(StatusCode::OK);

    // Dev asset serving (SERVE_ASSETS=true in tests).
    let file = icon.rsplit('/').next().unwrap();
    let res = app
        .call(Method::GET, &format!("/assets/{file}"), None, None, IP, &[])
        .await;
    res.assert(StatusCode::OK);
    assert_eq!(res.headers[header::CONTENT_TYPE], "image/png");
    assert!(
        res.headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    app.call(Method::GET, "/assets/../../etc/passwd", None, None, IP, &[])
        .await
        .assert(StatusCode::NOT_FOUND);
    app.call(Method::GET, "/assets/nope.png", None, None, IP, &[])
        .await
        .assert_problem(StatusCode::NOT_FOUND, "not_found");

    app.call(Method::GET, "/v1/content", None, None, IP, &[])
        .await
        .assert(StatusCode::UNAUTHORIZED);
}
