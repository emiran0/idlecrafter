use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Serialize, ToSchema)]
pub struct TicketResponse {
    /// Opens one socket: `GET /v1/ws?ticket=…`. Single use.
    pub ticket: String,
    /// Seconds until the ticket expires.
    pub expires_in: u32,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ConnectQuery {
    /// From `POST /v1/ws/ticket`.
    pub ticket: Option<String>,
}
