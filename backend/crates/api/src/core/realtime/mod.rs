//! Realtime plumbing shared by features (BACKEND §4, D41): the [`Hub`] of this instance's
//! sockets and the outbox [`dispatch`]er that feeds it. The socket itself lives in
//! `features::realtime`; client frames are handled by [`WsHandlers`] that features register.

pub mod dispatch;
mod hub;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::{Value, json};
use uuid::Uuid;

pub use hub::{Conn, Full, Hub, Kick, Registration};

use super::error::ApiError;
use super::state::AppState;

/// One serialised server → client frame. Cheap to clone: every recipient shares the bytes.
pub type Frame = axum::extract::ws::Utf8Bytes;

/// `{ "type", "seq"?, "data" }`. `seq` is the outbox id: clients drop a repeat (at-least-once).
pub fn frame(kind: &str, seq: Option<i64>, data: &Value) -> Frame {
    let v = match seq {
        Some(seq) => json!({ "type": kind, "seq": seq, "data": data }),
        None => json!({ "type": kind, "data": data }),
    };
    Frame::from(v.to_string())
}

/// `error { code, detail, retry_after? }`, echoing the client's `ref`.
pub fn error_frame(err: &ApiError, r#ref: Option<&str>) -> Frame {
    let mut v = json!({ "type": "error", "data": { "code": err.code, "detail": err.detail } });
    if let Some(secs) = err.retry_after {
        v["data"]["retry_after"] = Value::from(secs);
    }
    if let Some(r) = r#ref {
        v["ref"] = Value::from(r);
    }
    Frame::from(v.to_string())
}

/// Who sent a client frame.
#[derive(Debug, Clone, Copy)]
pub struct WsCaller {
    pub user_id: Uuid,
}

pub type HandlerFuture = Pin<Box<dyn Future<Output = Result<(), ApiError>> + Send>>;
pub type Handler = fn(AppState, WsCaller, Value) -> HandlerFuture;

/// Client frame types (`chat.send`, …) → the feature service that handles them. Built in
/// `app.rs`, so features never import each other.
#[derive(Default, Clone)]
pub struct WsHandlers(Arc<HashMap<&'static str, Handler>>);

impl WsHandlers {
    pub fn new(entries: impl IntoIterator<Item = (&'static str, Handler)>) -> Self {
        Self(Arc::new(entries.into_iter().collect()))
    }

    pub fn get(&self, kind: &str) -> Option<Handler> {
        self.0.get(kind).copied()
    }
}
