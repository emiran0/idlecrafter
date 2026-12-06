//! The axum application: router, middleware, feature modules (`features/<name>/`), OpenAPI,
//! WebSocket gateway and background housekeeping.
//!
//! Must not contain game rules; handlers call `domain` through feature services.
