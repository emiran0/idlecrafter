use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FightRequest {
    pub biome: String,
    pub difficulty: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BiomesView {
    /// Current energy (settled).
    pub energy: u32,
    pub biomes: Vec<BiomeView>,
}

/// Names, art and unlock requirements come from `/v1/content`; this is the live state.
#[derive(Debug, Serialize, ToSchema)]
pub struct BiomeView {
    pub key: String,
    pub unlocked: bool,
    /// Monster keys that can appear.
    pub monsters: Vec<String>,
    pub difficulties: Vec<DifficultyView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DifficultyView {
    pub key: String,
    /// Biome and difficulty both unlocked.
    pub unlocked: bool,
    /// Energy one fight costs right now (buffs and events included).
    pub energy_cost: u32,
    pub stat_mult: f64,
    pub loot_mult: f64,
    pub xp_mult: f64,
}
