//! The caller's account: profile, password change, deletion (SECURITY §2).

pub mod dto;
pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::{get, post};

use crate::core::state::AppState;

/// All routes are authenticated; the `user` rate-limit class comes with `AuthUser`.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me", get(handlers::me).delete(handlers::delete_account))
        .route("/me/password", post(handlers::change_password))
}
