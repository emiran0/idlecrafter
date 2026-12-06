use axum::response::Response;
use domain::Action;
use serde_json::json;

use super::dto::{SellRequest, UseRequest};
use crate::core::error::ApiError;
use crate::core::extract::content_key;
use crate::core::gameplay::Caller;
use crate::core::state::AppState;

pub async fn sell(
    state: &AppState,
    caller: Caller<'_>,
    req: SellRequest,
) -> Result<Response, ApiError> {
    let item = content_key(&req.item)?;
    let qty = req.qty;
    caller
        .write(state, "inventory.sell", json!(req), |_| {
            Ok(Action::Sell { item, qty })
        })
        .await
}

pub async fn use_item(
    state: &AppState,
    caller: Caller<'_>,
    key: &str,
    req: UseRequest,
) -> Result<Response, ApiError> {
    let item = content_key(key)?;
    let qty = req.qty;
    caller
        .write(
            state,
            "inventory.use_item",
            json!({ "item": key, "qty": qty }),
            |_| Ok(Action::UseItem { item, qty }),
        )
        .await
}
