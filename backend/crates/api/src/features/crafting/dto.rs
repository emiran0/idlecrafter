use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CraftEquipmentRequest {
    /// Equipment content key.
    pub key: String,
    /// 1 creates a new instance; N upgrades `instance` from tier N − 1.
    pub tier: u32,
    /// Required for tier > 1.
    pub instance: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct QueueJobRequest {
    /// Recipe content key.
    pub recipe: String,
    /// Units to make (≥ 1).
    pub count: u64,
}
