use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema)]
pub struct Me {
    pub id: Uuid,
    pub username: String,
    pub email: String,
    pub email_verified: bool,
    /// `false`: made with Apple; "forgot password" can add one.
    pub has_password: bool,
    /// Signs in with Apple. Deleting the account then needs a fresh Apple sign-in.
    pub apple_connected: bool,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

#[derive(Deserialize, ToSchema)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Deserialize, ToSchema)]
pub struct DeleteAccountRequest {
    /// Required unless the account is connected to Apple.
    pub password: Option<String>,
    /// Required if the account is connected to Apple.
    pub apple: Option<AppleConfirmation>,
}

/// A fresh Sign in with Apple, to confirm a deletion.
#[derive(Deserialize, ToSchema)]
pub struct AppleConfirmation {
    pub identity_token: String,
    /// The random value whose SHA-256 (lowercase hex) went into the Apple request.
    pub nonce: String,
    /// The one-time code of the same sign-in. The server uses it to end the app's access.
    pub authorization_code: String,
}
