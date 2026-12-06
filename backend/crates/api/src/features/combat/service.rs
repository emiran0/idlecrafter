use axum::response::Response;
use domain::Action;
use domain::actions::fight::{energy_cost, unlocked};
use serde_json::json;
use uuid::Uuid;

use super::dto::{BiomeView, BiomesView, DifficultyView, FightRequest};
use crate::core::error::ApiError;
use crate::core::extract::{AuthUser, content_key};
use crate::core::gameplay::{self, BattleView, Caller};
use crate::core::state::AppState;
use crate::core::view::to_timestamp;

pub async fn biomes(state: &AppState, user: AuthUser) -> Result<BiomesView, ApiError> {
    let (s, _, now) = gameplay::settled(state, user).await?;
    let rules = &state.rules;
    let now = to_timestamp(now);
    let biomes = rules
        .biomes
        .iter()
        .map(|(key, b)| {
            let open = unlocked(&s, rules, &b.unlock);
            BiomeView {
                key: key.as_str().to_owned(),
                unlocked: open,
                monsters: b
                    .monsters
                    .iter()
                    .map(|(m, _)| m.as_str().to_owned())
                    .collect(),
                difficulties: b
                    .difficulties
                    .iter()
                    .map(|d| DifficultyView {
                        key: d.key.as_str().to_owned(),
                        unlocked: open && unlocked(&s, rules, &d.unlock),
                        energy_cost: energy_cost(&s, rules, key, d.energy, now),
                        stat_mult: d.stat_mult,
                        loot_mult: d.loot_mult,
                        xp_mult: d.xp_mult,
                    })
                    .collect(),
            }
        })
        .collect();
    Ok(BiomesView {
        energy: s.energy,
        biomes,
    })
}

/// One fight. The seed comes from the OS, never from the client (D37), and is stored with
/// the battle so it can be replayed.
pub async fn fight(
    state: &AppState,
    caller: Caller<'_>,
    req: FightRequest,
) -> Result<Response, ApiError> {
    let biome = content_key(&req.biome)?;
    let difficulty = content_key(&req.difficulty)?;
    let seed = gameplay::seed()?;
    caller
        .write(state, "combat.fight", json!(req), |_| {
            Ok(Action::Fight {
                biome,
                difficulty,
                seed,
            })
        })
        .await
}

pub async fn get_fight(state: &AppState, user: AuthUser, id: Uuid) -> Result<BattleView, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let b = db::battles::get(&mut conn, user.user_id, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(BattleView {
        id: b.id,
        created_at: b.created_at,
        report: b.report,
    })
}
