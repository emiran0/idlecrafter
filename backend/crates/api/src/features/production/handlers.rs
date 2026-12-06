use axum::extract::State;
use axum::response::Response;
use domain::{Action, InstanceId};
use serde_json::json;

use super::dto::SetEnabledRequest;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Ctx, Json, Path};
use crate::core::gameplay::{self, GameResponse, IdempotencyKey, Write};
use crate::core::state::AppState;

/// Enable or disable a tool (producer).
#[utoipa::path(patch, path = "/v1/equipment/{id}", tag = "production", security(("bearer" = [])),
    params(("id" = u64, Path, description = "Instance id"),
           ("Idempotency-Key" = Option<String>, Header, description = "UUID; retries return the stored response")),
    request_body = SetEnabledRequest,
    responses((status = 200, body = GameResponse),
              (status = 404, description = "`not_found`", body = Problem),
              (status = 409, description = "`not_ready`, `wrong_kind`, …", body = Problem)))]
pub async fn set_enabled(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Path(id): Path<u64>,
    Json(req): Json<SetEnabledRequest>,
) -> Result<Response, ApiError> {
    gameplay::write(
        &state,
        Write {
            user,
            ctx: &ctx,
            idempotency,
            name: "production.set_enabled",
            fingerprint: json!({ "instance": id, "enabled": req.enabled }),
            action: |_: &domain::PlayerState| {
                Ok(Action::SetEnabled {
                    instance: InstanceId(id),
                    enabled: req.enabled,
                })
            },
        },
    )
    .await
}
