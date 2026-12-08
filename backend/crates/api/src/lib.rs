//! The axum application: router, middleware, feature modules (`features/<name>/`), OpenAPI,
//! WebSocket gateway and background housekeeping.
//!
//! Must not contain game rules; handlers call `domain` through feature services.

pub mod admin;
mod app;
pub mod core;
pub mod features;
pub mod openapi;
pub mod startup;
#[cfg(test)]
mod test_support;

pub use app::router;
