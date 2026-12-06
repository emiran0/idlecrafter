use axum::http::StatusCode;
use axum::response::Response;
use domain::{Action, InstanceId};
use serde_json::json;

use crate::core::error::ApiError;
use crate::core::gameplay::Caller;
use crate::core::state::AppState;

pub async fn equip(state: &AppState, caller: Caller<'_>, id: u64) -> Result<Response, ApiError> {
    caller
        .write(state, "equipment.equip", json!({ "instance": id }), |_| {
            Ok(Action::Equip {
                instance: InstanceId(id),
            })
        })
        .await
}

/// The engine unequips by slot; the API addresses the instance, so the slot is looked up
/// in the settled, locked state.
pub async fn unequip(state: &AppState, caller: Caller<'_>, id: u64) -> Result<Response, ApiError> {
    caller
        .write(state, "equipment.unequip", json!({ "instance": id }), |s| {
            s.equipped
                .iter()
                .find(|(_, i)| i.0 == id)
                .map(|(slot, _)| Action::Unequip { slot: slot.clone() })
                .ok_or_else(|| {
                    ApiError::new(StatusCode::CONFLICT, "not_equipped", "Action refused")
                        .detail("this instance isn't equipped")
                })
        })
        .await
}

pub async fn upgrade(state: &AppState, caller: Caller<'_>, id: u64) -> Result<Response, ApiError> {
    caller
        .write(
            state,
            "equipment.upgrade",
            json!({ "instance": id }),
            |_| {
                Ok(Action::Upgrade {
                    instance: InstanceId(id),
                })
            },
        )
        .await
}
