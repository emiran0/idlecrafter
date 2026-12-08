//! Player summaries, grants and revocations, and trade reversal (D47).

use axum::http::StatusCode;
use db::market::Trade;
use db::sanctions::Sanction;
use domain::actions::admin::Adjustment;
use domain::actions::market::InstanceSnapshot;
use domain::{Action, Event, Gold};
use serde_json::json;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Account, Operator, find_user, finish, now};
use crate::core::error::ApiError;
use crate::core::gameplay::{action_error, open_player, persist};
use crate::core::state::AppState;
use crate::core::view::to_timestamp;

/// What `user show` prints.
#[derive(Debug, Clone)]
pub struct UserSummary {
    pub account: Account,
    pub created_at: OffsetDateTime,
    pub email_verified: bool,
    /// As last persisted (not settled): `None` until the player first played.
    pub player: Option<db::players::Summary>,
    pub live_sessions: i64,
    pub active_sanctions: Vec<Sanction>,
}

pub async fn user_summary(state: &AppState, who: &str) -> Result<UserSummary, ApiError> {
    let at = now(state);
    let mut conn = state.pool.acquire().await?;
    let account = find_user(&mut conn, who).await?;
    let user = db::users::get(&mut conn, account.id)
        .await?
        .ok_or_else(|| ApiError::internal(&"account vanished"))?;
    let player = db::players::summary(&mut conn, account.id).await?;
    let live_sessions = db::sessions::live_count(&mut conn, account.id, at).await?;
    let active_sanctions = db::sanctions::list_for(&mut conn, account.id)
        .await?
        .into_iter()
        .filter(|s| s.lifted_at.is_none() && s.until.is_none_or(|u| u > at))
        .collect();
    Ok(UserSummary {
        account,
        created_at: user.created_at,
        email_verified: user.email_verified_at.is_some(),
        player,
        live_sessions,
        active_sanctions,
    })
}

/// Settles one locked player, applies `adjustment` and persists it, in the caller's
/// transaction. The player's devices get the events like any other write.
async fn adjust_locked(
    conn: &mut PgConnection,
    state: &AppState,
    user: Uuid,
    at: OffsetDateTime,
    adjustment: Adjustment,
) -> Result<Vec<Event>, ApiError> {
    let (mut player, mut events) = open_player(conn, state, user, at, None).await?;
    let out = domain::apply(
        &mut player,
        &state.rules,
        to_timestamp(at),
        &Action::Adjust { adjustment },
    )
    .map_err(action_error)?;
    events.extend(out.events);
    persist(conn, state, user, &player, &events).await?;
    Ok(events)
}

/// Grants and revokes gold, items and instances (`admin-cli grant` / `revoke`). All or
/// nothing: a revocation the player can't cover is refused with the engine's code.
pub async fn adjust(
    state: &AppState,
    op: &Operator,
    who: &str,
    adjustment: Adjustment,
    apply: bool,
) -> Result<(Account, Vec<Event>), ApiError> {
    let at = now(state);
    let mut tx = state.pool.begin().await?;
    let user = find_user(&mut tx, who).await?;
    let details = serde_json::to_value(&adjustment).map_err(|e| ApiError::internal(&e))?;
    let events = adjust_locked(&mut tx, state, user.id, at, adjustment).await?;
    op.audit(&mut tx, Some(user.id), "adjust", details, at)
        .await?;
    finish(tx, apply).await?;
    Ok((user, events))
}

fn trade_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "trade_not_found", "No such trade")
}

pub async fn trade(state: &AppState, id: Uuid) -> Result<Trade, ApiError> {
    let mut conn = state.pool.acquire().await?;
    db::market::trade(&mut conn, id)
        .await?
        .ok_or_else(trade_not_found)
}

/// What a reversal moved.
#[derive(Debug, Clone)]
pub struct TradeReversal {
    pub trade: Trade,
    /// Gold back to the buyer: the full price, fee included.
    pub buyer_refund: Gold,
    /// Gold taken from the seller: the proceeds, or 0 if they were never paid out.
    pub seller_clawback: Gold,
}

fn gold(v: i64) -> Result<Gold, ApiError> {
    Gold::new(v).map_err(|e| ApiError::internal(&e))
}

/// What the buyer gives back and the seller gets back: the stack, or the instance.
fn goods(t: &Trade, qty: u64) -> Result<(Adjustment, Adjustment), ApiError> {
    if let Some(v) = &t.instance {
        let snap: InstanceSnapshot =
            serde_json::from_value(v.clone()).map_err(|e| ApiError::internal(&e))?;
        return Ok((
            Adjustment {
                take_instances: vec![snap.clone()],
                ..Adjustment::default()
            },
            Adjustment {
                give_instances: vec![snap],
                ..Adjustment::default()
            },
        ));
    }
    let key = domain::ContentKey::new(t.item_key.as_str()).map_err(|e| ApiError::internal(&e))?;
    let items: domain::QtyMap = [(key, qty)].into_iter().collect();
    Ok((
        Adjustment {
            take: items.clone(),
            ..Adjustment::default()
        },
        Adjustment {
            give: items,
            ..Adjustment::default()
        },
    ))
}

/// Undoes a market trade: the buyer returns the goods and gets the full price back (the fee
/// is refunded too); the seller returns the proceeds and gets the goods back. Both players
/// are locked in user-id order, settled and collected first, all in one transaction. A
/// shortfall on either side refuses the whole reversal (D47).
pub async fn reverse_trade(
    state: &AppState,
    op: &Operator,
    id: Uuid,
    apply: bool,
) -> Result<TradeReversal, ApiError> {
    let at = now(state);
    let mut tx = state.pool.begin().await?;
    let t = db::market::trade(&mut tx, id)
        .await?
        .ok_or_else(trade_not_found)?;
    let already = || {
        ApiError::new(
            StatusCode::CONFLICT,
            "already_reversed",
            "This trade was already reversed",
        )
    };
    if t.reversed_at.is_some() {
        return Err(already());
    }
    // Lock order: player rows by user id, then the trade row (market writes lock their own
    // player first, then market rows, so this can't deadlock with them).
    let mut ids = [t.buyer_id, t.seller_id];
    ids.sort();
    for user in ids {
        // Settles and collects; adjust_locked re-reads the (already locked) row below.
        let (player, events) = open_player(&mut tx, state, user, at, None).await?;
        persist(&mut tx, state, user, &player, &events).await?;
    }
    let t = db::market::lock_trade(&mut tx, id)
        .await?
        .ok_or_else(trade_not_found)?;
    if t.reversed_at.is_some() {
        return Err(already());
    }

    let qty = u64::try_from(t.qty).map_err(|e| ApiError::internal(&e))?;
    let price = gold(t.unit_price)?
        .checked_mul(t.qty)
        .map_err(|e| ApiError::internal(&e))?;
    // If the seller's collection failed (it is retried later), the proceeds never reached
    // them: void the payout instead of clawing it back.
    let seller_clawback = if t.paid_out_at.is_some() {
        gold(t.proceeds)?
    } else {
        db::market::void_payout(&mut tx, t.id, at).await?;
        Gold::ZERO
    };
    let (goods_out, goods_in) = goods(&t, qty)?;
    let buyer = Adjustment {
        gold_in: price,
        ..goods_out
    };
    let seller = Adjustment {
        gold_out: seller_clawback,
        ..goods_in
    };
    let side = |who: &'static str| {
        move |e: ApiError| {
            let detail = e.detail.clone().unwrap_or_default();
            e.detail(format!("{who}: {detail}"))
        }
    };
    adjust_locked(&mut tx, state, t.buyer_id, at, buyer)
        .await
        .map_err(side("buyer"))?;
    adjust_locked(&mut tx, state, t.seller_id, at, seller)
        .await
        .map_err(side("seller"))?;
    if !db::market::mark_reversed(&mut tx, t.id, op.name(), at).await? {
        return Err(already());
    }
    let details = json!({
        "trade": t.id,
        "buyer": t.buyer_id,
        "seller": t.seller_id,
        "item": t.item_key,
        "instance": t.instance,
        "qty": t.qty,
        "buyer_refund": price,
        "fee_refunded": t.fee,
        "seller_clawback": seller_clawback,
    });
    op.audit(
        &mut tx,
        Some(t.buyer_id),
        "trade_reverse",
        details.clone(),
        at,
    )
    .await?;
    op.audit(&mut tx, Some(t.seller_id), "trade_reverse", details, at)
        .await?;
    finish(tx, apply).await?;
    Ok(TradeReversal {
        trade: t,
        buyer_refund: price,
        seller_clawback,
    })
}
