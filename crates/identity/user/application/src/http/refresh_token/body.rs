//! The request body of the token refresh (`RefreshTokenDto`) and its rules.

use std::borrow::Cow;

use serde::Deserialize;
use utoipa::ToSchema;
use validator::{Validate, ValidationError};

/// Symfony `NotBlank`.
pub const NOT_BLANK_CODE: &str = "c1051bb4-d103-4f74-8988-acbcafc7fdc3";

/// The message key of a blank value.
const NOT_BLANK_KEY: &str = "not.blank";

/// What a client sends to refresh its tokens.
#[derive(Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = EmptyResponse::RefreshTokenDto)]
pub struct RefreshTokenBody {
    /// The refresh token the client holds.
    #[serde(default)]
    #[validate(custom(function = "not_blank"))]
    #[schema(required = true, min_length = 1, pattern = r"^[^\u0000]+$")]
    pub refresh_token: String,
}

impl std::fmt::Debug for RefreshTokenBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshTokenBody").finish_non_exhaustive()
    }
}

fn not_blank(value: &str) -> Result<(), ValidationError> {
    if value.is_empty() {
        Err(ValidationError::new(NOT_BLANK_CODE).with_message(Cow::Borrowed(NOT_BLANK_KEY)))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
