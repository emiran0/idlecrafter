//! Outbox → sockets (D41). One task per instance holds `LISTEN outbox`, fetches the rows
//! each notification names and routes them to the local [`Hub`](super::Hub). Notifications
//! arrive only after commit. After a lost listener connection it catches up on rows it missed.
//!
//! | Topic | Frame | To |
//! |---|---|---|
//! | `player.<uuid>` | `player.event` | that user's sockets |
//! | `chat` (`kind: message`) | `chat.message` | everyone except users who muted the sender |
//! | `chat` (`kind: deleted`) | `chat.deleted` | everyone |
//! | `chat` (`kind: removed`) | `chat.removed` | everyone |
//! | `mutes.<uuid>` | `chat.mute` | that user's sockets (and updates their live mute sets) |

use std::time::Duration;

use serde_json::Value;
use sqlx::postgres::PgListener;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::{Hub, frame};
use crate::core::state::AppState;

/// Rows fetched per batch (notifications and catch-up).
const BATCH: usize = 500;

/// Runs forever, reconnecting after errors or a lost connection.
pub async fn run(state: AppState) {
    run_with(state, None).await;
}

/// [`run`], signalling `ready` once it listens (tests wait for it).
pub async fn run_with(state: AppState, mut ready: Option<oneshot::Sender<()>>) {
    let mut last: Option<i64> = None;
    loop {
        if let Err(e) = listen(&state, &mut last, &mut ready).await {
            tracing::warn!(error = %e, "outbox listener failed; retrying");
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn listen(
    state: &AppState,
    last: &mut Option<i64>,
    ready: &mut Option<oneshot::Sender<()>>,
) -> Result<(), sqlx::Error> {
    let mut listener = PgListener::connect_with(&state.pool).await?;
    listener.listen(db::outbox::CHANNEL).await?;
    match *last {
        // First start: only what happens from now on.
        None => {
            let mut conn = state.pool.acquire().await?;
            *last = Some(db::outbox::max_id(&mut conn).await?);
        }
        Some(_) => catch_up(state, last).await?,
    }
    if let Some(tx) = ready.take() {
        let _ = tx.send(());
    }
    loop {
        let Some(n) = listener.try_recv().await? else {
            // The connection dropped. Start over: LISTEN first, then catch up, so nothing that
            // commits in between is missed.
            return Ok(());
        };
        let mut ids: Vec<i64> = n.payload().parse().ok().into_iter().collect();
        while ids.len() < BATCH {
            let Some(n) = listener.next_buffered() else {
                break;
            };
            ids.extend(n.payload().parse::<i64>().ok());
        }
        if ids.is_empty() {
            continue;
        }
        let mut conn = state.pool.acquire().await?;
        let mut rows = db::outbox::fetch(&mut conn, &ids).await?;
        // Notifications arrive in commit order; ids don't (a mute must apply before a message
        // that committed after it).
        rows.sort_by_key(|r| ids.iter().position(|&id| id == r.id));
        deliver(state, &mut conn, &rows, last).await?;
    }
}

async fn catch_up(state: &AppState, last: &mut Option<i64>) -> Result<(), sqlx::Error> {
    let mut conn = state.pool.acquire().await?;
    loop {
        let rows = db::outbox::after(
            &mut conn,
            last.unwrap_or(0),
            i64::try_from(BATCH).unwrap_or(i64::MAX),
        )
        .await?;
        let done = rows.len() < BATCH;
        deliver(state, &mut conn, &rows, last).await?;
        if done {
            return Ok(());
        }
    }
}

async fn deliver(
    state: &AppState,
    conn: &mut sqlx::PgConnection,
    rows: &[db::outbox::Row],
    last: &mut Option<i64>,
) -> Result<(), sqlx::Error> {
    if rows.is_empty() {
        return Ok(());
    }
    for row in rows {
        route(&state.hub, row);
    }
    let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    if let Some(&max) = ids.iter().max() {
        *last = Some(last.map_or(max, |l| l.max(max)));
    }
    db::outbox::mark_delivered(conn, &ids, state.clock.now()).await
}

fn uuid_at(v: &Value, key: &str) -> Option<Uuid> {
    v.get(key)?.as_str()?.parse().ok()
}

/// Routes one outbox row to the local sockets. Unknown topics are ignored.
pub fn route(hub: &Hub, row: &db::outbox::Row) {
    let seq = Some(row.id);
    let mut data = row.payload.clone();
    if row.topic == "chat" {
        let kind = data
            .as_object_mut()
            .and_then(|o| o.remove("kind"))
            .and_then(|k| k.as_str().map(str::to_owned));
        match kind.as_deref() {
            Some("message") => {
                let Some(sender) = uuid_at(&data, "user_id") else {
                    return;
                };
                hub.broadcast_from(Some(sender), &frame("chat.message", seq, &data));
            }
            Some("deleted") => hub.broadcast_from(None, &frame("chat.deleted", seq, &data)),
            Some("removed") => hub.broadcast_from(None, &frame("chat.removed", seq, &data)),
            _ => {}
        }
    } else if let Some(user) = row.topic.strip_prefix("player.") {
        let Ok(user) = user.parse::<Uuid>() else {
            return;
        };
        if let Some(o) = data.as_object_mut() {
            o.remove("user_id");
        }
        hub.send_to(user, &frame("player.event", seq, &data));
    } else if let Some(user) = row.topic.strip_prefix("mutes.") {
        let (Ok(user), Some(other), Some(muted)) = (
            user.parse::<Uuid>(),
            uuid_at(&data, "user_id"),
            data.get("muted").and_then(Value::as_bool),
        ) else {
            return;
        };
        hub.set_muted(user, other, muted);
        hub.send_to(user, &frame("chat.mute", seq, &data));
    }
}
