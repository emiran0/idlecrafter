use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// Either `{ item, qty, unit_price }` (stackable) or `{ instance, unit_price }`.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateListing {
    pub item: Option<String>,
    pub qty: Option<u64>,
    /// Instance id from your state.
    pub instance: Option<u64>,
    /// Gold per unit, 1..=`config.market.max_unit_price`.
    pub unit_price: i64,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct BuyRequest {
    /// Units to buy (1 for an instance).
    pub qty: u64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ListingView {
    pub id: Uuid,
    /// The item, or the equipment for instance listings.
    pub item: String,
    /// `{ equipment, tier, upgrade_level }` for instance listings.
    #[schema(value_type = Option<Object>)]
    pub instance: Option<serde_json::Value>,
    pub qty_total: i64,
    pub qty_remaining: i64,
    pub unit_price: i64,
    /// `active`, `sold_out`, `cancelled` or `expired`.
    pub status: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TradeView {
    pub id: Uuid,
    pub listing_id: Uuid,
    pub item: String,
    pub qty: i64,
    pub unit_price: i64,
    /// Paid by the buyer.
    pub total: i64,
    /// Kept by the market (gold sink).
    pub fee: i64,
    /// Credited to the seller at their next request.
    pub proceeds: i64,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BrowseQuery {
    /// Only this item (or equipment) key.
    pub item: Option<String>,
    pub cursor: Option<String>,
    /// 1–100, default 50.
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BrowsePage {
    pub listings: Vec<BrowseEntry>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BrowseEntry {
    pub id: Uuid,
    pub seller_id: Uuid,
    pub seller: String,
    pub item: String,
    #[schema(value_type = Option<Object>)]
    pub instance: Option<serde_json::Value>,
    pub qty_remaining: i64,
    pub unit_price: i64,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: OffsetDateTime,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MyMarket {
    pub listings: Vec<ListingView>,
    pub trades: Vec<MyTrade>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MyTrade {
    #[serde(flatten)]
    pub trade: TradeView,
    /// `buyer` or `seller`.
    pub role: &'static str,
    /// Seller side: whether the proceeds were credited yet.
    pub paid_out: bool,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct HistoryQuery {
    pub item: String,
    /// RFC 3339; default 30 days before `to`.
    pub from: Option<String>,
    /// RFC 3339; default now. At most 90 days after `from`.
    pub to: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct History {
    pub item: String,
    pub days: Vec<DayView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DayView {
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub day: OffsetDateTime,
    pub volume: i64,
    pub min_price: i64,
    pub max_price: i64,
    pub avg_price: i64,
}
