//! The request body of the confirmation (`ConfirmTwoFactorDto`) and its rules.

use serde::Deserialize;
use utoipa::ToSchema;
use validator::Validate;

use crate::http::two_factor::rules::{not_blank, totp_code};

/// What a client sends to confirm the setup.
#[derive(Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = EmptyResponse::ConfirmTwoFactorDto)]
pub struct ConfirmTwoFactorBody {
    /// The six digits that the authenticator shows.
    #[serde(default)]
    #[validate(custom(function = "not_blank"), custom(function = "totp_code"))]
    #[schema(required = true, pattern = r"^(\d{6})$")]
    pub two_factor_code: String,
}

impl std::fmt::Debug for ConfirmTwoFactorBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmTwoFactorBody")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
