//! Every write locks both users' rows in id order first (BACKEND §6), so crossing requests,
//! duplicates and limit checks are decided one at a time.

use axum::http::StatusCode;
use db::social::{self, Request};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::dto::{FriendView, FriendsResponse, RequestView, RequestsResponse, SendResult};
use crate::core::error::ApiError;
use crate::core::extract::AuthUser;
use crate::core::session::new_id;
use crate::core::state::AppState;

fn conflict(code: &'static str, detail: &str) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, code, "Friend action refused").detail(detail)
}

fn not_found(code: &'static str) -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, code, "Not found")
}

fn limits(state: &AppState) -> (i64, i64) {
    let f = &state.content.config.friends;
    (i64::from(f.max), i64::from(f.max_pending))
}

/// Locks both users; `user_not_found` if the other one is gone.
async fn lock_pair(conn: &mut PgConnection, me: Uuid, other: Uuid) -> Result<(), ApiError> {
    let found = social::lock_users(conn, &[me, other]).await?;
    if !found.contains(&other) {
        return Err(not_found("user_not_found"));
    }
    if !found.contains(&me) {
        return Err(ApiError::unauthorized());
    }
    Ok(())
}

/// Both may have room for one more friend.
async fn check_room(
    conn: &mut PgConnection,
    state: &AppState,
    a: Uuid,
    b: Uuid,
) -> Result<(), ApiError> {
    let (max, _) = limits(state);
    for u in [a, b] {
        if social::friend_count(conn, u).await? >= max {
            return Err(conflict("friend_limit", "a friend list is full"));
        }
    }
    Ok(())
}

async fn notify(
    conn: &mut PgConnection,
    state: &AppState,
    to: Uuid,
    kind: &str,
    from: Uuid,
) -> Result<(), ApiError> {
    db::outbox::push(
        conn,
        &format!("player.{to}"),
        &json!({ "user_id": to, "friend_event": kind, "from": from }),
        state.clock.now(),
    )
    .await?;
    Ok(())
}

pub async fn send(
    state: &AppState,
    user: AuthUser,
    username: &str,
) -> Result<(StatusCode, SendResult), ApiError> {
    let name = username.trim();
    if name.is_empty() || name.len() > 64 {
        return Err(not_found("user_not_found"));
    }
    let me = user.user_id;
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let other = social::user_by_name(&mut tx, name)
        .await?
        .ok_or_else(|| not_found("user_not_found"))?;
    if other == me {
        return Err(ApiError::validation(
            "cannot_friend_self",
            "you can't send a friend request to yourself",
        ));
    }
    lock_pair(&mut tx, me, other).await?;
    if social::are_friends(&mut tx, me, other).await? {
        return Err(conflict("already_friends", "you are already friends"));
    }
    if social::request_between(&mut tx, me, other).await?.is_some() {
        return Err(conflict("request_exists", "a request is already pending"));
    }
    // They already asked: accept instead of crossing requests.
    if let Some(theirs) = social::request_between(&mut tx, other, me).await? {
        check_room(&mut tx, state, me, other).await?;
        social::delete_request(&mut tx, theirs.id).await?;
        social::befriend(&mut tx, me, other, now).await?;
        notify(&mut tx, state, other, "accepted", me).await?;
        tx.commit().await?;
        return Ok((
            StatusCode::OK,
            SendResult {
                status: "accepted",
                request_id: None,
                user_id: other,
            },
        ));
    }
    check_room(&mut tx, state, me, other).await?;
    let (_, max_pending) = limits(state);
    if social::outgoing_count(&mut tx, me).await? >= max_pending {
        return Err(conflict("pending_limit", "too many pending requests"));
    }
    let id = new_id(now);
    social::insert_request(
        &mut tx,
        &Request {
            id,
            from_id: me,
            to_id: other,
            created_at: now,
        },
    )
    .await?;
    notify(&mut tx, state, other, "request_received", me).await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        SendResult {
            status: "pending",
            request_id: Some(id),
            user_id: other,
        },
    ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    /// I received it (accept, decline).
    Incoming,
    /// I sent it (cancel).
    Outgoing,
}

/// Loads a request the caller is on the right side of, and locks both users. Anything else
/// is `request_not_found` (no hint whether the id exists).
async fn own_request(
    conn: &mut PgConnection,
    me: Uuid,
    id: Uuid,
    side: Side,
) -> Result<Request, ApiError> {
    let missing = || not_found("request_not_found");
    let r = social::request_by_id(conn, id).await?.ok_or_else(missing)?;
    let mine = match side {
        Side::Incoming => r.to_id == me,
        Side::Outgoing => r.from_id == me,
    };
    if !mine {
        return Err(missing());
    }
    let other = if side == Side::Incoming {
        r.from_id
    } else {
        r.to_id
    };
    lock_pair(conn, me, other).await?;
    // Re-read under the locks: it may have been resolved meanwhile.
    social::request_by_id(conn, id).await?.ok_or_else(missing)
}

pub async fn accept(state: &AppState, user: AuthUser, id: Uuid) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    let r = own_request(&mut tx, user.user_id, id, Side::Incoming).await?;
    check_room(&mut tx, state, r.from_id, r.to_id).await?;
    social::delete_request(&mut tx, r.id).await?;
    social::befriend(&mut tx, r.from_id, r.to_id, state.clock.now()).await?;
    notify(&mut tx, state, r.from_id, "accepted", r.to_id).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn decline(state: &AppState, user: AuthUser, id: Uuid) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    let r = own_request(&mut tx, user.user_id, id, Side::Incoming).await?;
    social::delete_request(&mut tx, r.id).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn cancel(state: &AppState, user: AuthUser, id: Uuid) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    let r = own_request(&mut tx, user.user_id, id, Side::Outgoing).await?;
    social::delete_request(&mut tx, r.id).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn remove(state: &AppState, user: AuthUser, other: Uuid) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    social::lock_users(&mut tx, &[user.user_id, other]).await?;
    if !social::unfriend(&mut tx, user.user_id, other).await? {
        return Err(not_found("not_friends"));
    }
    tx.commit().await?;
    Ok(())
}

pub async fn list(state: &AppState, user: AuthUser) -> Result<FriendsResponse, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let friends = social::friends(&mut conn, user.user_id)
        .await?
        .into_iter()
        .map(|f| FriendView {
            user_id: f.user_id,
            username: f.username,
            since: f.since,
            total_level: f.total_level,
        })
        .collect();
    Ok(FriendsResponse { friends })
}

pub async fn requests(state: &AppState, user: AuthUser) -> Result<RequestsResponse, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let view = |r: social::RequestRow| RequestView {
        id: r.id,
        user_id: r.user_id,
        username: r.username,
        created_at: r.created_at,
    };
    Ok(RequestsResponse {
        incoming: social::incoming(&mut conn, user.user_id)
            .await?
            .into_iter()
            .map(view)
            .collect(),
        outgoing: social::outgoing(&mut conn, user.user_id)
            .await?
            .into_iter()
            .map(view)
            .collect(),
    })
}
