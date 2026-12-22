//! Registration, login, sessions, email verification and password reset (SECURITY §2).

mod apple;
#[cfg(test)]
mod apple_tests;
pub mod dto;
pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::middleware::from_fn_with_state;
use axum::routing::post;

use crate::core::rate_limit;
use crate::core::state::AppState;

pub fn router(state: &AppState) -> Router<AppState> {
    let public = Router::new()
        .route("/auth/register", post(handlers::register))
        .route("/auth/login", post(handlers::login))
        .route("/auth/apple", post(handlers::apple))
        .route("/auth/password/forgot", post(handlers::forgot_password))
        .route("/auth/password/reset", post(handlers::reset_password))
        .route_layer(from_fn_with_state(state.clone(), rate_limit::auth_class));
    let refresh = Router::new()
        .route("/auth/refresh", post(handlers::refresh))
        .route_layer(from_fn_with_state(state.clone(), rate_limit::refresh_class));
    // Authenticated: the `user` class is applied by the `AuthUser` extractor.
    let authed = Router::new()
        .route("/auth/logout", post(handlers::logout))
        .route("/auth/logout-all", post(handlers::logout_all))
        .route("/auth/verify-email", post(handlers::verify_email))
        .route(
            "/auth/verify-email/resend",
            post(handlers::resend_verification),
        );
    public.merge(refresh).merge(authed)
}
