use axum::response::Response;
use domain::{Action, InstanceId};
use serde_json::json;

use crate::core::error::ApiError;
use crate::core::gameplay::Caller;
use crate::core::state::AppState;

pub async fn set_enabled(
    state: &AppState,
    caller: Caller<'_>,
    id: u64,
    enabled: bool,
) -> Result<Response, ApiError> {
    caller
        .write(
            state,
            "production.set_enabled",
            json!({ "instance": id, "enabled": enabled }),
            |_| {
                Ok(Action::SetEnabled {
                    instance: InstanceId(id),
                    enabled,
                })
            },
        )
        .await
}
