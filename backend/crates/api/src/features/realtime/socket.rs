//! One task per socket: drains the socket's hub queue, reads client frames, and runs the
//! heartbeat. Every write has a timeout, so a stalled client only ever costs its own task.

use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message, WebSocket};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Instant, MissedTickBehavior, interval_at, timeout};

use super::service::Opened;
use crate::core::error::ApiError;
use crate::core::realtime::{Conn, Frame, Kick, WsCaller, WsHandlers, error_frame, frame};
use crate::core::state::AppState;

/// Largest client message (bytes).
pub const MAX_INBOUND: usize = 4 * 1024;
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// A client frame's handler (one DB transaction) may take this long; meanwhile the socket's
/// queue isn't drained.
const HANDLER_TIMEOUT: Duration = Duration::from_secs(5);
/// Unanswered `ping`s before the socket is closed.
const MAX_UNANSWERED: u8 = 2;
/// Malformed or unknown frames per window before the socket is closed.
const MAX_BAD_FRAMES: u32 = 10;
/// Client frames per window before the socket is closed (chat has its own, lower limit).
const MAX_FRAMES: u32 = 30;
const FRAME_WINDOW: Duration = Duration::from_secs(10);
const MAX_REF_LEN: usize = 64;

/// Close codes (RFC 6455 §7.4; 4000+ are ours).
const GOING_AWAY: u16 = 1001;
const POLICY: u16 = 1008;
const HEARTBEAT_TIMEOUT: u16 = 4000;
const SESSION_ENDED: u16 = 4001;

#[derive(Deserialize)]
struct ClientFrame {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    data: Value,
    #[serde(rename = "ref", default)]
    r#ref: Option<String>,
}

fn bad(code: &'static str, detail: &str) -> ApiError {
    ApiError::validation(code, detail)
}

/// Sends one frame. `false` if the client is gone, stalled past the timeout, or kicked meanwhile.
async fn write(ws: &mut WebSocket, conn: &Conn, text: Frame) -> bool {
    tokio::select! {
        r = timeout(WRITE_TIMEOUT, ws.send(Message::Text(text))) => matches!(r, Ok(Ok(()))),
        _ = conn.kicked() => false,
    }
}

const fn kick_close(kick: Kick) -> (u16, &'static str) {
    match kick {
        Kick::TooSlow => (POLICY, "too slow"),
        Kick::Shutdown => (GOING_AWAY, "server restarting"),
    }
}

pub async fn run(state: AppState, handlers: WsHandlers, mut ws: WebSocket, opened: Opened) {
    let Opened {
        user_id,
        family_id,
        registration,
    } = opened;
    let (conn, mut rx, _guard) = (registration.conn, registration.rx, registration.guard);
    let every = state.config.ws.ping;
    let mut ping = interval_at(Instant::now() + every, every);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut unanswered: u8 = 0;
    let mut bad_frames: u32 = 0;
    let (mut window_start, mut frames) = (Instant::now(), 0u32);
    let caller = WsCaller { user_id };

    let close: Option<(u16, &'static str)> = loop {
        tokio::select! {
            kick = conn.kicked() => break Some(kick_close(kick)),
            out = rx.recv() => {
                let Some(text) = out else { break None };
                if !write(&mut ws, &conn, text).await {
                    break None;
                }
            }
            inbound = ws.recv() => {
                let text = match inbound {
                    None | Some(Err(_) | Ok(Message::Close(_))) => break None,
                    // Protocol-level pings are answered by the WebSocket layer.
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    Some(Ok(Message::Binary(_))) => None,
                    Some(Ok(Message::Text(t))) => Some(t),
                };
                if window_start.elapsed() >= FRAME_WINDOW {
                    (window_start, frames, bad_frames) = (Instant::now(), 0, 0);
                }
                frames += 1;
                if frames > MAX_FRAMES {
                    break Some((POLICY, "too many frames"));
                }
                let parsed = text
                    .as_deref()
                    .and_then(|t| serde_json::from_str::<ClientFrame>(t).ok())
                    .filter(|f| f.r#ref.as_ref().is_none_or(|r| r.len() <= MAX_REF_LEN));
                let Some(f) = parsed else {
                    bad_frames += 1;
                    let err = bad("invalid_frame", "expected a JSON text frame { type, data, ref? }");
                    if bad_frames >= MAX_BAD_FRAMES || !write(&mut ws, &conn, error_frame(&err, None)).await {
                        break Some((POLICY, "too many bad frames"));
                    }
                    continue;
                };
                if f.kind == "pong" {
                    unanswered = 0;
                    continue;
                }
                let result = if let Some(handle) = handlers.get(&f.kind) {
                    timeout(HANDLER_TIMEOUT, handle(state.clone(), caller, f.data))
                        .await
                        .unwrap_or_else(|_| Err(ApiError::new(
                            axum::http::StatusCode::SERVICE_UNAVAILABLE,
                            "timeout",
                            "Try again",
                        )))
                } else {
                    bad_frames += 1;
                    Err(bad("unknown_type", "unknown frame type"))
                };
                if bad_frames >= MAX_BAD_FRAMES {
                    break Some((POLICY, "too many bad frames"));
                }
                if let Err(e) = result
                    && !write(&mut ws, &conn, error_frame(&e, f.r#ref.as_deref())).await
                {
                    break None;
                }
            }
            _ = ping.tick() => {
                if unanswered >= MAX_UNANSWERED {
                    break Some((HEARTBEAT_TIMEOUT, "heartbeat timeout"));
                }
                if !session_live(&state, family_id).await {
                    break Some((SESSION_ENDED, "session ended"));
                }
                unanswered += 1;
                if !write(&mut ws, &conn, frame("ping", None, &json!({}))).await {
                    break None;
                }
            }
        }
    };
    // `None`: the client is gone, or a write was cut off mid-frame by a kick; either way there is
    // no clean stream left to send a close frame on.
    if let Some((code, reason)) = close {
        let msg = Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        }));
        let _ = timeout(CLOSE_TIMEOUT, ws.send(msg)).await;
    }
}

/// Logout, logout-all, a password change or account deletion ends the socket too. A database
/// hiccup doesn't: the next heartbeat checks again.
async fn session_live(state: &AppState, family_id: uuid::Uuid) -> bool {
    let check = async {
        let mut conn = state.pool.acquire().await?;
        db::sessions::family_active(&mut conn, family_id, state.clock.now()).await
    };
    match check.await {
        Ok(live) => live,
        Err(e) => {
            tracing::warn!(error = %e, "websocket session check failed");
            true
        }
    }
}
