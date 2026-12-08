//! Lock order: the caller's player row (via `Session`), then listing rows. A buyer never locks
//! the seller; the seller collects proceeds at their next request (D40).

use axum::http::StatusCode;
use axum::response::Response;
use db::market::{Cursor, Listing, NewTrade};
use domain::actions::market::{InstanceSnapshot, split};
use domain::{Action, Event, Gold, InstanceId};
use serde_json::json;
use sqlx::PgConnection;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::dto::{
    BrowseEntry, BrowsePage, BrowseQuery, BuyRequest, CreateListing, DayView, History,
    HistoryQuery, ListingView, MyMarket, MyTrade, TradeView,
};
use crate::core::error::ApiError;
use crate::core::extract::{AuthUser, content_key};
use crate::core::gameplay::{self, Caller, Session};
use crate::core::sanction;
use crate::core::session::new_id;
use crate::core::state::AppState;
use db::sanctions::Kind;

pub const DEFAULT_LIMIT: u32 = 50;
pub const MAX_LIMIT: u32 = 100;
pub const MAX_HISTORY_DAYS: i64 = 90;
const MY_TRADES: i64 = 50;

fn conflict(code: &'static str, detail: &str) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, code, "Market action refused").detail(detail)
}

fn listing_view(l: &Listing) -> ListingView {
    ListingView {
        id: l.id,
        item: l.item_key.clone(),
        instance: l.instance.clone(),
        qty_total: l.qty_total,
        qty_remaining: l.qty_remaining,
        unit_price: l.unit_price,
        status: l.status.clone(),
        created_at: l.created_at,
        expires_at: l.expires_at,
    }
}

/// D22: listing and buying need a verified email, and no market freeze (D47).
async fn require_access(
    conn: &mut PgConnection,
    user: Uuid,
    now: OffsetDateTime,
) -> Result<(), ApiError> {
    sanction::ensure_clear(conn, user, Kind::MarketFreeze, now).await?;
    let u = db::users::get(conn, user)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    if u.email_verified_at.is_none() {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "email_not_verified",
            "Verify your email to use the market",
        ));
    }
    Ok(())
}

fn to_i64(v: u64) -> Result<i64, ApiError> {
    i64::try_from(v).map_err(|_| ApiError::validation("invalid_quantity", "quantity too large"))
}

/// Runs `f` inside a session; on `Err` keeps the settle and commits (like refused actions).
macro_rules! or_refuse {
    ($session:ident, $state:expr, $e:expr) => {
        match $e {
            Ok(v) => v,
            Err(err) => return Err($session.refuse($state, err).await),
        }
    };
}

pub async fn create(
    state: &AppState,
    caller: Caller<'_>,
    req: CreateListing,
) -> Result<Response, ApiError> {
    let unit_price = Gold::new(req.unit_price)
        .map_err(|_| ApiError::validation("price_out_of_range", "unit_price must be positive"))?;
    let (action, item_key, qty) = match (&req.item, req.qty, req.instance) {
        (Some(item), Some(qty), None) => {
            let item = content_key(item)?;
            let key = item.as_str().to_owned();
            (
                Action::ListItems {
                    item,
                    qty,
                    unit_price,
                },
                Some(key),
                qty,
            )
        }
        (None, None, Some(id)) => (
            Action::ListInstance {
                instance: InstanceId(id),
                price: unit_price,
            },
            None,
            1,
        ),
        _ => {
            return Err(ApiError::validation(
                "invalid_listing",
                "send either { item, qty, unit_price } or { instance, unit_price }",
            ));
        }
    };
    let hash = gameplay::request_hash("market.list", &json!(req))?;
    let mut session = Session::begin(state, caller.user.user_id, Some(caller.ctx)).await?;
    if let Some(stored) = session.replay(caller.idempotency, &hash).await? {
        return Ok(stored);
    }
    or_refuse!(
        session,
        state,
        require_access(&mut session.tx, session.user_id, session.now).await
    );
    let out = or_refuse!(session, state, session.apply(state, &action));
    let listing = new_listing(state, &session, &out.events, item_key, qty, unit_price)?;
    db::market::insert_listing(&mut session.tx, &listing).await?;
    let action_json = serde_json::to_value(&action).map_err(|e| ApiError::internal(&e))?;
    gameplay::audit_write(
        &mut session.tx,
        state,
        caller.ctx,
        session.user_id,
        "market.list",
        &json!({ "listing": listing.id, "action": action_json }),
        &session.events,
    )
    .await?;
    let view = serde_json::to_value(listing_view(&listing)).map_err(|e| ApiError::internal(&e))?;
    gameplay::finish(
        state,
        session,
        caller.idempotency,
        &hash,
        None,
        Some(view),
        None,
    )
    .await
}

/// The listing row for goods that just went into escrow (`events` of the list action).
fn new_listing(
    state: &AppState,
    session: &Session,
    events: &[Event],
    item_key: Option<String>,
    qty: u64,
    unit_price: Gold,
) -> Result<Listing, ApiError> {
    let snapshot = events.iter().find_map(|e| match e {
        Event::InstanceListed {
            equipment,
            tier,
            upgrade_level,
            ..
        } => Some(InstanceSnapshot {
            equipment: equipment.clone(),
            tier: *tier,
            upgrade_level: *upgrade_level,
        }),
        _ => None,
    });
    let item_key = match (item_key, &snapshot) {
        (Some(k), _) => k,
        (None, Some(s)) => s.equipment.as_str().to_owned(),
        (None, None) => return Err(ApiError::internal(&"listing without goods")),
    };
    let now = session.now;
    let lifetime = i64::try_from(state.rules.config.market.listing_secs).unwrap_or(i64::MAX / 2);
    Ok(Listing {
        id: new_id(now),
        seller_id: session.user_id,
        item_key,
        instance: snapshot
            .as_ref()
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| ApiError::internal(&e))?,
        qty_total: to_i64(qty)?,
        qty_remaining: to_i64(qty)?,
        unit_price: unit_price.get(),
        status: "active".into(),
        created_at: now,
        expires_at: now + Duration::seconds(lifetime),
    })
}

fn not_found_listing() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "listing_not_found", "Not found")
}

pub async fn cancel(state: &AppState, caller: Caller<'_>, id: Uuid) -> Result<Response, ApiError> {
    let hash = gameplay::request_hash("market.cancel", &json!({ "listing": id }))?;
    let mut session = Session::begin(state, caller.user.user_id, Some(caller.ctx)).await?;
    if let Some(stored) = session.replay(caller.idempotency, &hash).await? {
        return Ok(stored);
    }
    or_refuse!(
        session,
        state,
        sanction::ensure_clear(
            &mut session.tx,
            session.user_id,
            Kind::MarketFreeze,
            session.now
        )
        .await
    );
    let found = db::market::lock_listing(&mut session.tx, id).await?;
    let listing = or_refuse!(
        session,
        state,
        found
            .filter(|l| l.seller_id == session.user_id)
            .ok_or_else(not_found_listing)
    );
    if listing.status != "active" {
        let err = conflict("listing_unavailable", "this listing is no longer active");
        return Err(session.refuse(state, err).await);
    }
    // Return the unsold remainder.
    let (items, instances) = goods(&listing)?;
    let action = Action::MarketCollect {
        proceeds: Gold::ZERO,
        items,
        instances,
    };
    or_refuse!(session, state, session.apply(state, &action));
    if !db::market::cancel(&mut session.tx, id, session.now).await? {
        return Err(ApiError::internal(&"listing changed under lock"));
    }
    gameplay::audit_write(
        &mut session.tx,
        state,
        caller.ctx,
        session.user_id,
        "market.cancel",
        &json!({ "listing": id }),
        &session.events,
    )
    .await?;
    let view = serde_json::to_value(ListingView {
        status: "cancelled".into(),
        ..listing_view(&listing)
    })
    .map_err(|e| ApiError::internal(&e))?;
    gameplay::finish(
        state,
        session,
        caller.idempotency,
        &hash,
        None,
        Some(view),
        None,
    )
    .await
}

/// The unsold goods of a listing as engine values.
fn goods(l: &Listing) -> Result<(domain::QtyMap, Vec<InstanceSnapshot>), ApiError> {
    let mut items = domain::QtyMap::new();
    let mut instances = Vec::new();
    if l.qty_remaining > 0 {
        if let Some(v) = &l.instance {
            instances.push(serde_json::from_value(v.clone()).map_err(|e| ApiError::internal(&e))?);
        } else {
            let key =
                domain::ContentKey::new(l.item_key.as_str()).map_err(|e| ApiError::internal(&e))?;
            items.insert(key, u64::try_from(l.qty_remaining).unwrap_or(0));
        }
    }
    Ok((items, instances))
}

/// Who may buy how much: not the seller, only active unexpired listings, enough left.
fn check_buy(session: &Session, listing: &Listing, qty: u64) -> Result<i64, ApiError> {
    if listing.seller_id == session.user_id {
        return Err(conflict("cannot_buy_own", "you can't buy your own listing"));
    }
    if listing.status != "active" || listing.expires_at <= session.now {
        return Err(conflict(
            "listing_unavailable",
            "this listing is no longer active",
        ));
    }
    if qty == 0 {
        return Err(ApiError::validation(
            "invalid_quantity",
            "qty must be at least 1",
        ));
    }
    let qty = to_i64(qty)?;
    if qty > listing.qty_remaining {
        return Err(conflict("insufficient_quantity", "not that many left"));
    }
    Ok(qty)
}

/// The buyer's engine action for `qty` from `listing`.
fn buy_action(listing: &Listing, qty: u64, unit_price: Gold) -> Result<Action, ApiError> {
    Ok(match &listing.instance {
        Some(v) => Action::BuyInstance {
            snapshot: serde_json::from_value(v.clone()).map_err(|e| ApiError::internal(&e))?,
            price: unit_price,
        },
        None => Action::BuyItems {
            item: domain::ContentKey::new(listing.item_key.as_str())
                .map_err(|e| ApiError::internal(&e))?,
            qty,
            unit_price,
        },
    })
}

/// Takes `qty` from the listing and records the trade (fee and the seller's proceeds, paid at
/// the seller's next request); tells the seller through the outbox.
async fn record_trade(
    state: &AppState,
    session: &mut Session,
    listing: &Listing,
    unit_price: Gold,
    qty: i64,
) -> Result<TradeView, ApiError> {
    let now = session.now;
    if !db::market::fill(&mut session.tx, listing.id, qty, now).await? {
        return Err(ApiError::internal(&"listing fill failed under lock"));
    }
    let total = unit_price
        .checked_mul(qty)
        .map_err(|e| ApiError::internal(&e))?;
    let (fee, proceeds) = split(&state.rules, total).map_err(|e| ApiError::internal(&e))?;
    let trade = TradeView {
        id: new_id(now),
        listing_id: listing.id,
        item: listing.item_key.clone(),
        qty,
        unit_price: listing.unit_price,
        total: total.get(),
        fee: fee.get(),
        proceeds: proceeds.get(),
        created_at: now,
    };
    db::market::insert_trade(
        &mut session.tx,
        NewTrade {
            id: trade.id,
            listing_id: listing.id,
            buyer_id: session.user_id,
            seller_id: listing.seller_id,
            item_key: &listing.item_key,
            instance: listing.instance.as_ref(),
            qty,
            unit_price: listing.unit_price,
            fee: trade.fee,
            proceeds: trade.proceeds,
            at: now,
        },
    )
    .await?;
    let note = json!({ "user_id": listing.seller_id, "market_event": "sold", "listing": listing.id, "qty": qty });
    db::outbox::push(
        &mut session.tx,
        &format!("player.{}", listing.seller_id),
        &note,
        now,
    )
    .await?;
    Ok(trade)
}

pub async fn buy(
    state: &AppState,
    caller: Caller<'_>,
    id: Uuid,
    req: BuyRequest,
) -> Result<Response, ApiError> {
    let hash = gameplay::request_hash("market.buy", &json!({ "listing": id, "qty": req.qty }))?;
    let mut session = Session::begin(state, caller.user.user_id, Some(caller.ctx)).await?;
    if let Some(stored) = session.replay(caller.idempotency, &hash).await? {
        return Ok(stored);
    }
    or_refuse!(
        session,
        state,
        require_access(&mut session.tx, session.user_id, session.now).await
    );
    // Lock order: the buyer's player row (above), then the listing.
    let found = db::market::lock_listing(&mut session.tx, id).await?;
    let listing = or_refuse!(session, state, found.ok_or_else(not_found_listing));
    let qty = or_refuse!(session, state, check_buy(&session, &listing, req.qty));
    let unit_price = Gold::new(listing.unit_price).map_err(|e| ApiError::internal(&e))?;
    let action = buy_action(&listing, req.qty, unit_price)?;
    or_refuse!(session, state, session.apply(state, &action));
    let trade = record_trade(state, &mut session, &listing, unit_price, qty).await?;
    let audit = json!({
        "listing": id, "trade": trade.id, "seller": listing.seller_id,
        "qty": qty, "total": trade.total, "fee": trade.fee,
    });
    gameplay::audit_write(
        &mut session.tx,
        state,
        caller.ctx,
        session.user_id,
        "market.buy",
        &audit,
        &session.events,
    )
    .await?;
    let view = serde_json::to_value(&trade).map_err(|e| ApiError::internal(&e))?;
    gameplay::finish(
        state,
        session,
        caller.idempotency,
        &hash,
        None,
        None,
        Some(view),
    )
    .await
}

fn invalid_cursor() -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, "invalid_cursor", "Invalid cursor")
}

fn encode(c: &Cursor) -> String {
    format!(
        "{}_{}_{}",
        c.unit_price,
        c.created_at.unix_timestamp_nanos() / 1000,
        c.id.simple()
    )
}

fn decode(s: &str) -> Result<Cursor, ApiError> {
    let parts: Vec<&str> = s.split('_').collect();
    let [price, micros, id] = parts.as_slice() else {
        return Err(invalid_cursor());
    };
    let micros: i128 = micros.parse().map_err(|_| invalid_cursor())?;
    Ok(Cursor {
        unit_price: price.parse().map_err(|_| invalid_cursor())?,
        created_at: OffsetDateTime::from_unix_timestamp_nanos(micros * 1000)
            .map_err(|_| invalid_cursor())?,
        id: id.parse().map_err(|_| invalid_cursor())?,
    })
}

pub async fn browse(state: &AppState, q: BrowseQuery) -> Result<BrowsePage, ApiError> {
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(ApiError::validation(
            "invalid_limit",
            format!("limit must be 1-{MAX_LIMIT}"),
        ));
    }
    let item = q.item.as_deref().map(content_key).transpose()?;
    let after = q.cursor.as_deref().map(decode).transpose()?;
    let mut conn = state.pool.acquire().await?;
    let rows = db::market::browse(
        &mut conn,
        item.as_ref().map(domain::ContentKey::as_str),
        after,
        state.clock.now(),
        i64::from(limit) + 1,
    )
    .await?;
    let n = usize::try_from(limit).unwrap_or(usize::MAX);
    let next_cursor = (rows.len() > n).then(|| {
        let r = &rows[n - 1];
        encode(&Cursor {
            unit_price: r.unit_price,
            created_at: r.created_at,
            id: r.id,
        })
    });
    let listings = rows
        .into_iter()
        .take(n)
        .map(|r| BrowseEntry {
            id: r.id,
            seller_id: r.seller_id,
            seller: r.seller,
            item: r.item_key,
            instance: r.instance,
            qty_remaining: r.qty_remaining,
            unit_price: r.unit_price,
            created_at: r.created_at,
            expires_at: r.expires_at,
        })
        .collect();
    Ok(BrowsePage {
        listings,
        next_cursor,
    })
}

pub async fn me(state: &AppState, user: AuthUser) -> Result<MyMarket, ApiError> {
    // Collect proceeds and returned escrow first, so the lists are current.
    gameplay::settled(state, user).await?;
    let mut conn = state.pool.acquire().await?;
    let listings = db::market::active_of(&mut conn, user.user_id)
        .await?
        .iter()
        .map(listing_view)
        .collect();
    let trades = db::market::trades_of(&mut conn, user.user_id, MY_TRADES)
        .await?
        .into_iter()
        .map(|t| MyTrade {
            role: if t.seller_id == user.user_id {
                "seller"
            } else {
                "buyer"
            },
            paid_out: t.paid_out_at.is_some(),
            trade: TradeView {
                id: t.id,
                listing_id: t.listing_id,
                item: t.item_key,
                qty: t.qty,
                unit_price: t.unit_price,
                total: t.qty.saturating_mul(t.unit_price),
                fee: t.fee,
                proceeds: t.proceeds,
                created_at: t.created_at,
            },
        })
        .collect();
    Ok(MyMarket { listings, trades })
}

fn parse_time(field: &str, v: &str) -> Result<OffsetDateTime, ApiError> {
    OffsetDateTime::parse(v, &time::format_description::well_known::Rfc3339)
        .map_err(|_| ApiError::validation("invalid_time", format!("{field} must be RFC 3339")))
}

pub async fn history(state: &AppState, q: HistoryQuery) -> Result<History, ApiError> {
    let item = content_key(&q.item)?;
    let to = match &q.to {
        Some(t) => parse_time("to", t)?,
        None => state.clock.now(),
    };
    let from = match &q.from {
        Some(f) => parse_time("from", f)?,
        None => to - Duration::days(30),
    };
    if from >= to || to - from > Duration::days(MAX_HISTORY_DAYS) {
        return Err(ApiError::validation(
            "invalid_range",
            format!("from must be before to, at most {MAX_HISTORY_DAYS} days apart"),
        ));
    }
    let mut conn = state.pool.acquire().await?;
    let days = db::market::history(&mut conn, item.as_str(), from, to)
        .await?
        .into_iter()
        .map(|d| DayView {
            day: d.day,
            volume: d.volume,
            min_price: d.min_price,
            max_price: d.max_price,
            avg_price: d.avg_price,
        })
        .collect();
    Ok(History {
        item: item.as_str().to_owned(),
        days,
    })
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn cursor_round_trips() {
        let c = Cursor {
            unit_price: 42,
            created_at: time::macros::datetime!(2027-01-01 00:00:00.5 UTC),
            id: Uuid::from_u128(7),
        };
        assert_eq!(decode(&encode(&c)).unwrap(), c);
        for bad in ["", "1_2", "x_2_3", "1_2_nope"] {
            assert_eq!(decode(bad).unwrap_err().code, "invalid_cursor", "{bad}");
        }
    }
}
