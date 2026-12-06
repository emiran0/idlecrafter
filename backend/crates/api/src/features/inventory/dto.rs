use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SellRequest {
    pub item: String,
    /// ≥ 1.
    pub qty: u64,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UseRequest {
    /// ≥ 1.
    pub qty: u64,
}
