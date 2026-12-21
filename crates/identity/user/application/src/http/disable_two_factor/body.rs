//! The request body of disabling (`DisableTwoFactorDto`) and its rules.

use serde::Deserialize;
use utoipa::ToSchema;
use validator::Validate;

use crate::http::two_factor::rules::{not_blank, totp_or_recovery_code};

/// What a client sends to turn two-factor authentication off.
#[derive(Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = EmptyResponse::DisableTwoFactorDto)]
pub struct DisableTwoFactorBody {
    /// Six digits from the authenticator, or a recovery code.
    #[serde(default)]
    #[validate(
        custom(function = "not_blank"),
        custom(function = "totp_or_recovery_code")
    )]
    #[schema(
        required = true,
        pattern = r"^(.*(^\d{6}$|^[A-Za-z0-9]{4}-[A-Za-z0-9]{4}$).*)$"
    )]
    pub two_factor_code: String,
}

impl std::fmt::Debug for DisableTwoFactorBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DisableTwoFactorBody")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
