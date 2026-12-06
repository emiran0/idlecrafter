use crate::core::error::ApiError;
use crate::core::extract::AuthUser;
use crate::core::gameplay::{self, GameResponse};
use crate::core::state::AppState;

pub async fn state(state: &AppState, user: AuthUser) -> Result<GameResponse, ApiError> {
    gameplay::read(state, user).await
}
