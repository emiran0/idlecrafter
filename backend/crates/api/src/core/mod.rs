//! Shared plumbing for every feature: config, clock, errors, extractors, mailer, rate
//! limits and the application state.

pub mod apple;
pub mod bundle;
pub mod cache;
pub mod clock;
pub mod config;
pub mod error;
pub mod extract;
pub mod gameplay;
pub mod mailer;
pub mod rate_limit;
pub mod realtime;
pub mod sanction;
pub mod session;
pub mod state;
pub mod view;
