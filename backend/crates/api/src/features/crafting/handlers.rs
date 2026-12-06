use axum::extract::State;
use axum::response::Response;
use domain::{Action, InstanceId};
use serde_json::json;

use super::dto::{CraftEquipmentRequest, QueueJobRequest};
use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Ctx, Json, Path, content_key};
use crate::core::gameplay::{self, GameResponse, IdempotencyKey, Write};
use crate::core::state::AppState;

/// Craft equipment: tier 1 makes a new instance (up to `max_instances`), tier N upgrades an
/// owned tier N − 1 instance. Paid at once; usable after the craft time.
#[utoipa::path(post, path = "/v1/equipment/craft", tag = "crafting", security(("bearer" = [])),
    params(("Idempotency-Key" = Option<String>, Header, description = "UUID; retries return the stored response")),
    request_body = CraftEquipmentRequest,
    responses((status = 200, body = GameResponse),
              (status = 404, description = "`unknown_content`, `not_found`", body = Problem),
              (status = 409, description = "`level_too_low`, `insufficient_items`, `insufficient_gold`, `max_instances`, `wrong_tier`, `not_craftable`, …", body = Problem),
              (status = 422, description = "`invalid_key`", body = Problem)))]
pub async fn craft_equipment(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Json(req): Json<CraftEquipmentRequest>,
) -> Result<Response, ApiError> {
    let equipment = content_key(&req.key)?;
    gameplay::write(
        &state,
        Write {
            user,
            ctx: &ctx,
            idempotency,
            name: "crafting.craft_equipment",
            fingerprint: json!(req),
            action: |_: &domain::PlayerState| {
                Ok(Action::CraftEquipment {
                    equipment,
                    tier: req.tier,
                    instance: req.instance.map(InstanceId),
                })
            },
        },
    )
    .await
}

/// Queue a recipe on a station.
#[utoipa::path(post, path = "/v1/stations/{id}/jobs", tag = "crafting", security(("bearer" = [])),
    params(("id" = u64, Path, description = "Station instance id"),
           ("Idempotency-Key" = Option<String>, Header, description = "UUID; retries return the stored response")),
    request_body = QueueJobRequest,
    responses((status = 200, body = GameResponse),
              (status = 404, body = Problem),
              (status = 409, description = "`queue_full`, `insufficient_items`, `level_too_low`, `station_tier_too_low`, `not_ready`, …", body = Problem),
              (status = 422, description = "`invalid_quantity`, `invalid_key`", body = Problem)))]
pub async fn queue_job(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Path(id): Path<u64>,
    Json(req): Json<QueueJobRequest>,
) -> Result<Response, ApiError> {
    let recipe = content_key(&req.recipe)?;
    gameplay::write(
        &state,
        Write {
            user,
            ctx: &ctx,
            idempotency,
            name: "crafting.queue_job",
            fingerprint: json!({ "station": id, "recipe": req.recipe, "count": req.count }),
            action: |_: &domain::PlayerState| {
                Ok(Action::QueueRecipe {
                    station: InstanceId(id),
                    recipe,
                    count: req.count,
                })
            },
        },
    )
    .await
}

/// Cancel a queued job; unstarted units are refunded.
#[utoipa::path(delete, path = "/v1/stations/{id}/jobs/{job_id}", tag = "crafting", security(("bearer" = [])),
    params(("id" = u64, Path, description = "Station instance id"),
           ("job_id" = u64, Path, description = "Job id"),
           ("Idempotency-Key" = Option<String>, Header, description = "UUID; retries return the stored response")),
    responses((status = 200, body = GameResponse), (status = 404, body = Problem)))]
pub async fn cancel_job(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Path((id, job_id)): Path<(u64, u64)>,
) -> Result<Response, ApiError> {
    gameplay::write(
        &state,
        Write {
            user,
            ctx: &ctx,
            idempotency,
            name: "crafting.cancel_job",
            fingerprint: json!({ "station": id, "job": job_id }),
            action: |_: &domain::PlayerState| {
                Ok(Action::CancelJob {
                    station: InstanceId(id),
                    job: InstanceId(job_id),
                })
            },
        },
    )
    .await
}
