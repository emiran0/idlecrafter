//! The content bundle (`GET /v1/content`, `ETag` = content version) and, in dev, the icons.

pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::get;

use crate::core::state::AppState;

/// `/v1/content` is authenticated (`user` class).
pub fn router() -> Router<AppState> {
    Router::new().route("/content", get(handlers::content))
}

/// `/assets/{file}` (outside `/v1`), mounted only when `SERVE_ASSETS=true` (every environment,
/// D52). Static and immutable; Caddy in front just proxies them.
pub fn assets_router(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/assets/{file}", get(handlers::asset))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::core::rate_limit::public_class,
        ))
}
