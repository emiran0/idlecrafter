//! Market listings and trades (GAME_DESIGN §11, D40). Lock order is always "player row, then
//! listing rows"; a buyer never locks the seller.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Listing {
    pub id: Uuid,
    pub seller_id: Uuid,
    pub item_key: String,
    pub instance: Option<serde_json::Value>,
    pub qty_total: i64,
    pub qty_remaining: i64,
    pub unit_price: i64,
    pub status: String,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

pub async fn insert_listing(conn: &mut PgConnection, l: &Listing) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO market_listings (id, seller_id, item_key, instance, qty_total, qty_remaining,
                                      unit_price, status, created_at, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        l.id,
        l.seller_id,
        l.item_key,
        l.instance,
        l.qty_total,
        l.qty_remaining,
        l.unit_price,
        l.status,
        l.created_at,
        l.expires_at,
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn lock_listing(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<Listing>, sqlx::Error> {
    sqlx::query_as!(
        Listing,
        "SELECT id, seller_id, item_key, instance, qty_total, qty_remaining, unit_price, status,
                created_at, expires_at
         FROM market_listings WHERE id = $1 FOR UPDATE",
        id
    )
    .fetch_optional(conn)
    .await
}

/// Takes `qty` from an active listing. The `qty_remaining >= qty` condition is a second guard
/// behind the row lock; `false` means nothing changed.
pub async fn fill(
    conn: &mut PgConnection,
    id: Uuid,
    qty: i64,
    at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE market_listings
         SET qty_remaining = qty_remaining - $2,
             status = CASE WHEN qty_remaining - $2 = 0 THEN 'sold_out' ELSE status END,
             closed_at = CASE WHEN qty_remaining - $2 = 0 THEN $3 ELSE closed_at END
         WHERE id = $1 AND status = 'active' AND qty_remaining >= $2 AND expires_at > $3",
        id,
        qty,
        at
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Cancels an active listing whose escrow the caller returns in the same transaction.
pub async fn cancel(
    conn: &mut PgConnection,
    id: Uuid,
    at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE market_listings SET status = 'cancelled', closed_at = $2, escrow_returned = true
         WHERE id = $1 AND status = 'active'",
        id,
        at
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected() == 1)
}

pub struct NewTrade<'a> {
    pub id: Uuid,
    pub listing_id: Uuid,
    pub buyer_id: Uuid,
    pub seller_id: Uuid,
    pub item_key: &'a str,
    pub instance: Option<&'a serde_json::Value>,
    pub qty: i64,
    pub unit_price: i64,
    pub fee: i64,
    pub proceeds: i64,
    pub at: OffsetDateTime,
}

pub async fn insert_trade(conn: &mut PgConnection, t: NewTrade<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO market_trades (id, listing_id, buyer_id, seller_id, item_key, instance, qty,
                                    unit_price, fee, proceeds, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        t.id,
        t.listing_id,
        t.buyer_id,
        t.seller_id,
        t.item_key,
        t.instance,
        t.qty,
        t.unit_price,
        t.fee,
        t.proceeds,
        t.at,
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// What a seller has waiting: unpaid proceeds and the escrow of expired listings.
#[derive(Debug, Default, Clone)]
pub struct Pending {
    pub proceeds: i64,
    pub trade_ids: Vec<Uuid>,
    /// `(item_key, qty)` of expired stackable listings.
    pub items: Vec<(String, i64)>,
    /// `(listing id, instance snapshot)` of expired instance listings.
    pub instances: Vec<(Uuid, serde_json::Value)>,
    pub listing_ids: Vec<Uuid>,
}

impl Pending {
    pub fn is_empty(&self) -> bool {
        self.trade_ids.is_empty() && self.listing_ids.is_empty()
    }
}

/// Locks and returns the seller's unpaid trades and expired-but-unreturned listings. The
/// caller holds the seller's player lock (lock order: player, then listings).
pub async fn pending_for(
    conn: &mut PgConnection,
    seller: Uuid,
    now: OffsetDateTime,
) -> Result<Pending, sqlx::Error> {
    let trades = sqlx::query!(
        "SELECT id, proceeds FROM market_trades
         WHERE seller_id = $1 AND paid_out_at IS NULL FOR UPDATE",
        seller
    )
    .fetch_all(&mut *conn)
    .await?;
    let expired = sqlx::query!(
        "SELECT id, item_key, instance, qty_remaining FROM market_listings
         WHERE seller_id = $1 AND NOT escrow_returned
           AND (status = 'expired' OR (status = 'active' AND expires_at <= $2))
         FOR UPDATE",
        seller,
        now
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut p = Pending::default();
    for t in trades {
        p.proceeds = p.proceeds.saturating_add(t.proceeds);
        p.trade_ids.push(t.id);
    }
    for l in expired {
        p.listing_ids.push(l.id);
        if l.qty_remaining > 0 {
            match l.instance {
                Some(snap) => p.instances.push((l.id, snap)),
                None => p.items.push((l.item_key, l.qty_remaining)),
            }
        }
    }
    Ok(p)
}

/// Marks what [`pending_for`] returned as delivered to the seller.
pub async fn mark_collected(
    conn: &mut PgConnection,
    p: &Pending,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE market_trades SET paid_out_at = $2 WHERE id = ANY($1)",
        &p.trade_ids,
        at
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "UPDATE market_listings
         SET status = 'expired', escrow_returned = true, closed_at = COALESCE(closed_at, $2)
         WHERE id = ANY($1)",
        &p.listing_ids,
        at
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Browse position: price ↑, then oldest first, then id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub unit_price: i64,
    pub created_at: OffsetDateTime,
    pub id: Uuid,
}

#[derive(Debug, Clone)]
pub struct BrowseRow {
    pub id: Uuid,
    pub seller_id: Uuid,
    pub seller: String,
    pub item_key: String,
    pub instance: Option<serde_json::Value>,
    pub qty_remaining: i64,
    pub unit_price: i64,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

/// Active, unexpired listings, cheapest first, optionally for one item.
pub async fn browse(
    conn: &mut PgConnection,
    item: Option<&str>,
    after: Option<Cursor>,
    now: OffsetDateTime,
    limit: i64,
) -> Result<Vec<BrowseRow>, sqlx::Error> {
    let (price, at, id, has) = match after {
        Some(c) => (c.unit_price, c.created_at, c.id, true),
        None => (0, OffsetDateTime::UNIX_EPOCH, Uuid::nil(), false),
    };
    sqlx::query_as!(
        BrowseRow,
        r#"SELECT l.id, l.seller_id, u.username::text AS "seller!", l.item_key, l.instance,
                  l.qty_remaining, l.unit_price, l.created_at, l.expires_at
           FROM market_listings l JOIN users u ON u.id = l.seller_id AND u.deleted_at IS NULL
           WHERE l.status = 'active' AND l.expires_at > $1
             AND ($2::text IS NULL OR l.item_key = $2)
             AND (NOT $6 OR (l.unit_price, l.created_at, l.id) > ($3, $4, $5))
           ORDER BY l.unit_price, l.created_at, l.id
           LIMIT $7"#,
        now,
        item,
        price,
        at,
        id,
        has,
        limit
    )
    .fetch_all(conn)
    .await
}

/// The seller's active listings (including ones past expiry not yet collected).
pub async fn active_of(conn: &mut PgConnection, seller: Uuid) -> Result<Vec<Listing>, sqlx::Error> {
    sqlx::query_as!(
        Listing,
        "SELECT id, seller_id, item_key, instance, qty_total, qty_remaining, unit_price, status,
                created_at, expires_at
         FROM market_listings WHERE seller_id = $1 AND status = 'active'
         ORDER BY created_at DESC, id",
        seller
    )
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone)]
pub struct TradeRow {
    pub id: Uuid,
    pub listing_id: Uuid,
    pub buyer_id: Uuid,
    pub seller_id: Uuid,
    pub item_key: String,
    pub qty: i64,
    pub unit_price: i64,
    pub fee: i64,
    pub proceeds: i64,
    pub created_at: OffsetDateTime,
    pub paid_out_at: Option<OffsetDateTime>,
}

/// The user's most recent trades as buyer or seller.
pub async fn trades_of(
    conn: &mut PgConnection,
    user: Uuid,
    limit: i64,
) -> Result<Vec<TradeRow>, sqlx::Error> {
    sqlx::query_as!(
        TradeRow,
        "SELECT id, listing_id, buyer_id, seller_id, item_key, qty, unit_price, fee, proceeds,
                created_at, paid_out_at
         FROM market_trades WHERE buyer_id = $1 OR seller_id = $1
         ORDER BY created_at DESC, id LIMIT $2",
        user,
        limit
    )
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone)]
pub struct DayStats {
    pub day: OffsetDateTime,
    pub volume: i64,
    pub min_price: i64,
    pub max_price: i64,
    /// Volume-weighted average unit price, rounded down.
    pub avg_price: i64,
}

/// Daily price statistics of `item` in `[from, to]`.
pub async fn history(
    conn: &mut PgConnection,
    item: &str,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<DayStats>, sqlx::Error> {
    sqlx::query_as!(
        DayStats,
        r#"SELECT date_trunc('day', created_at, 'UTC') AS "day!",
                  sum(qty)::bigint AS "volume!",
                  min(unit_price) AS "min_price!",
                  max(unit_price) AS "max_price!",
                  floor(sum(qty * unit_price)::numeric / sum(qty))::bigint AS "avg_price!"
           FROM market_trades
           WHERE item_key = $1 AND created_at >= $2 AND created_at <= $3
           GROUP BY 1 ORDER BY 1"#,
        item,
        from,
        to
    )
    .fetch_all(conn)
    .await
}

/// Account deletion: active listings are cancelled and their escrow destroyed (SECURITY §2).
pub async fn destroy_listings_of(
    conn: &mut PgConnection,
    seller: Uuid,
    at: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE market_listings SET status = 'cancelled', closed_at = $2, escrow_returned = true
         WHERE seller_id = $1 AND status = 'active'",
        seller,
        at
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected())
}

/// One trade with everything an operator needs to reverse it (D47).
#[derive(Debug, Clone)]
pub struct Trade {
    pub id: Uuid,
    pub listing_id: Uuid,
    pub buyer_id: Uuid,
    pub seller_id: Uuid,
    pub item_key: String,
    pub instance: Option<serde_json::Value>,
    pub qty: i64,
    pub unit_price: i64,
    pub fee: i64,
    pub proceeds: i64,
    pub created_at: OffsetDateTime,
    pub paid_out_at: Option<OffsetDateTime>,
    pub reversed_at: Option<OffsetDateTime>,
    pub reversed_by: Option<String>,
}

pub async fn trade(conn: &mut PgConnection, id: Uuid) -> Result<Option<Trade>, sqlx::Error> {
    sqlx::query_as!(
        Trade,
        "SELECT id, listing_id, buyer_id, seller_id, item_key, instance, qty, unit_price, fee,
                proceeds, created_at, paid_out_at, reversed_at, reversed_by
         FROM market_trades WHERE id = $1",
        id
    )
    .fetch_optional(conn)
    .await
}

/// Locks the trade row. The caller already holds the player locks (lock order: players by
/// id, then market rows).
pub async fn lock_trade(conn: &mut PgConnection, id: Uuid) -> Result<Option<Trade>, sqlx::Error> {
    sqlx::query_as!(
        Trade,
        "SELECT id, listing_id, buyer_id, seller_id, item_key, instance, qty, unit_price, fee,
                proceeds, created_at, paid_out_at, reversed_at, reversed_by
         FROM market_trades WHERE id = $1 FOR UPDATE",
        id
    )
    .fetch_optional(conn)
    .await
}

/// Marks a trade reversed. `false` if it already was.
pub async fn mark_reversed(
    conn: &mut PgConnection,
    id: Uuid,
    by: &str,
    at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE market_trades SET reversed_at = $2, reversed_by = $3
         WHERE id = $1 AND reversed_at IS NULL",
        id,
        at,
        by
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Marks an unpaid trade as settled without paying the seller (a reversal before payout).
pub async fn void_payout(
    conn: &mut PgConnection,
    id: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE market_trades SET paid_out_at = $2 WHERE id = $1 AND paid_out_at IS NULL",
        id,
        at
    )
    .execute(conn)
    .await?;
    Ok(())
}
