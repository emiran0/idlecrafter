//! Request bodies. No `Debug` derive: they hold passwords and codes.

use serde::Deserialize;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
pub struct RegisterRequest {
    /// 3–20 characters `a-z`, `0-9`, `_` (case-insensitive).
    pub username: String,
    pub email: String,
    /// 10–128 characters, not a common password.
    pub password: String,
}

#[derive(Deserialize, ToSchema)]
pub struct LoginRequest {
    /// Email (if it contains `@`) or username.
    pub identifier: String,
    pub password: String,
}

#[derive(Deserialize, ToSchema)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

#[derive(Deserialize, ToSchema)]
pub struct VerifyEmailRequest {
    /// The 6-digit code from the email.
    pub code: String,
}

#[derive(Deserialize, ToSchema)]
pub struct ForgotPasswordRequest {
    pub email: String,
}

#[derive(Deserialize, ToSchema)]
pub struct ResetPasswordRequest {
    pub email: String,
    pub code: String,
    pub new_password: String,
}

#[derive(Deserialize, ToSchema)]
pub struct AppleRequest {
    /// The identity token from Sign in with Apple.
    pub identity_token: String,
    /// The random value whose SHA-256 (lowercase hex) went into the Apple request.
    pub nonce: String,
    /// Only for a new account, after `username_required`. Same rules as registration.
    pub username: Option<String>,
}
