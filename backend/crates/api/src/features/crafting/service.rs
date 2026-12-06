use axum::response::Response;
use domain::{Action, InstanceId};
use serde_json::json;

use super::dto::{CraftEquipmentRequest, QueueJobRequest};
use crate::core::error::ApiError;
use crate::core::extract::content_key;
use crate::core::gameplay::Caller;
use crate::core::state::AppState;

pub async fn craft_equipment(
    state: &AppState,
    caller: Caller<'_>,
    req: CraftEquipmentRequest,
) -> Result<Response, ApiError> {
    let equipment = content_key(&req.key)?;
    let (tier, instance) = (req.tier, req.instance.map(InstanceId));
    caller
        .write(state, "crafting.craft_equipment", json!(req), |_| {
            Ok(Action::CraftEquipment {
                equipment,
                tier,
                instance,
            })
        })
        .await
}

pub async fn queue_job(
    state: &AppState,
    caller: Caller<'_>,
    station: u64,
    req: QueueJobRequest,
) -> Result<Response, ApiError> {
    let recipe = content_key(&req.recipe)?;
    let count = req.count;
    caller
        .write(
            state,
            "crafting.queue_job",
            json!({ "station": station, "recipe": req.recipe, "count": count }),
            |_| {
                Ok(Action::QueueRecipe {
                    station: InstanceId(station),
                    recipe,
                    count,
                })
            },
        )
        .await
}

pub async fn cancel_job(
    state: &AppState,
    caller: Caller<'_>,
    station: u64,
    job: u64,
) -> Result<Response, ApiError> {
    caller
        .write(
            state,
            "crafting.cancel_job",
            json!({ "station": station, "job": job }),
            |_| {
                Ok(Action::CancelJob {
                    station: InstanceId(station),
                    job: InstanceId(job),
                })
            },
        )
        .await
}
