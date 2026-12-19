//! The request body of the completion of a sign-in (`CompleteTwoFactorDto`) and its rules.

use serde::Deserialize;
use utoipa::ToSchema;
use validator::Validate;

use crate::http::two_factor::rules::{not_blank, totp_or_recovery_code};

/// What a client sends to complete a sign-in with a second factor.
#[derive(Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = EmptyResponse::CompleteTwoFactorDto)]
pub struct CompleteTwoFactorBody {
    /// The identifier that the sign-in answered with.
    #[serde(default)]
    #[validate(custom(function = "not_blank"))]
    #[schema(required = true, min_length = 1, pattern = r"^[^\u0000]+$")]
    pub pending_session_id: String,
    /// Six digits from the authenticator, or a recovery code.
    #[serde(default)]
    #[validate(
        custom(function = "not_blank"),
        custom(function = "totp_or_recovery_code")
    )]
    #[schema(
        required = true,
        min_length = 1,
        pattern = r"^(.*(^\d{6}$|^[A-Za-z0-9]{4}-[A-Za-z0-9]{4}$).*)$"
    )]
    pub two_factor_code: String,
}

impl std::fmt::Debug for CompleteTwoFactorBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompleteTwoFactorBody")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
