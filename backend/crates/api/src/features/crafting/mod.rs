//! Crafting: equipment (new tier 1 or tier-up) and station jobs.

pub mod dto;
pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::{delete, post};

use crate::core::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/equipment/craft", post(handlers::craft_equipment))
        .route("/stations/{id}/jobs", post(handlers::queue_job))
        .route("/stations/{id}/jobs/{job_id}", delete(handlers::cancel_job))
}
