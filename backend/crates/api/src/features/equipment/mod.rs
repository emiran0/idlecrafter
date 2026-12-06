//! Weapons and armour: equip, unequip, upgrade.

pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::post;

use crate::core::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/equipment/{id}/equip", post(handlers::equip))
        .route("/equipment/{id}/unequip", post(handlers::unequip))
        .route("/equipment/{id}/upgrade", post(handlers::upgrade))
}
