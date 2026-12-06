use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Deserialize, ToSchema)]
pub struct SendRequest {
    pub username: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SendResult {
    /// `pending`, or `accepted` when they had already asked you (auto-accept).
    pub status: &'static str,
    /// The new request (when pending).
    pub request_id: Option<Uuid>,
    pub user_id: Uuid,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FriendsResponse {
    pub friends: Vec<FriendView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FriendView {
    pub user_id: Uuid,
    pub username: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub since: OffsetDateTime,
    /// Absent until they have played.
    pub total_level: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RequestsResponse {
    pub incoming: Vec<RequestView>,
    pub outgoing: Vec<RequestView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RequestView {
    pub id: Uuid,
    /// The other player.
    pub user_id: Uuid,
    pub username: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}
