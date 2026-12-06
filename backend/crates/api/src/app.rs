//! The router and its middleware stack.

use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::StatusCode;
use axum::middleware::{from_fn, map_request};
use axum::routing::get;
use tower::ServiceBuilder;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::core::error::{self, REQUEST_ID};
use crate::core::realtime::WsHandlers;
use crate::core::state::AppState;
use crate::features;

/// Request bodies are capped at 16 KiB (SECURITY §3).
pub const BODY_LIMIT: usize = 16 * 1024;

pub fn router(state: AppState) -> Router {
    let timeout = state.config.request_timeout;
    let v1 = Router::new()
        .merge(features::auth::router(&state))
        .merge(features::account::router())
        .merge(features::player::router())
        .merge(features::content::router())
        .merge(features::production::router())
        .merge(features::crafting::router())
        .merge(features::equipment::router())
        .merge(features::inventory::router())
        .merge(features::combat::router())
        .merge(features::quests::router())
        .merge(features::achievements::router())
        .merge(features::leaderboard::router())
        .merge(features::friends::router())
        .merge(features::market::router())
        .merge(features::chat::router())
        .merge(features::realtime::router(&state, ws_handlers()));

    let mut root = Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .nest("/v1", v1);
    if state.config.serve_assets {
        root = root.merge(features::content::assets_router(&state));
    }
    root
        .fallback(error::not_found)
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(
            ServiceBuilder::new()
                // Request ids are always ours: a client-sent one is dropped.
                .layer(map_request(strip_request_id))
                .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
                .layer(TraceLayer::new_for_http().make_span_with(
                    |req: &Request| {
                        let id = req
                            .headers()
                            .get(REQUEST_ID)
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("-");
                        tracing::info_span!("request", method = %req.method(), path = %req.uri().path(), request_id = %id)
                    },
                ))
                .layer(PropagateRequestIdLayer::x_request_id())
                .layer(from_fn(error::render_problems))
                .layer(TimeoutLayer::with_status_code(
                    StatusCode::REQUEST_TIMEOUT,
                    timeout,
                )),
        )
        .with_state(state)
}

/// Client socket frames → the feature that answers them (features never import each other).
fn ws_handlers() -> WsHandlers {
    WsHandlers::new(features::chat::ws_handlers())
}

async fn strip_request_id(mut req: Request) -> Request {
    req.headers_mut().remove(REQUEST_ID);
    req
}

/// Liveness: the process is up.
#[utoipa::path(get, path = "/healthz", tag = "ops", responses((status = 200, description = "ok")))]
pub async fn healthz() -> &'static str {
    "ok"
}

/// Readiness: the database answers.
#[utoipa::path(get, path = "/readyz", tag = "ops",
    responses((status = 200, description = "ready"), (status = 503, description = "database unavailable")))]
pub async fn readyz(State(state): State<AppState>) -> (StatusCode, &'static str) {
    match sqlx::query("SELECT 1").execute(&state.pool).await {
        Ok(_) => (StatusCode::OK, "ready"),
        Err(e) => {
            tracing::warn!(error = %e, "readiness check failed");
            (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
        }
    }
}
