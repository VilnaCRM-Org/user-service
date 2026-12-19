//! The request body of the sign-in (`SignInDto`) and its rules.

use std::borrow::Cow;

use serde::Deserialize;
use utoipa::ToSchema;
use validator::{Validate, ValidateEmail as _, ValidationError};

/// The longest e-mail address and the longest password.
pub const MAX_LENGTH: usize = 255;

/// Symfony `NotBlank`.
pub const NOT_BLANK_CODE: &str = "c1051bb4-d103-4f74-8988-acbcafc7fdc3";
/// Symfony `Email`.
pub const EMAIL_CODE: &str = "bd79c0ab-ddba-46cc-a703-a7a4b08de310";
/// Symfony `Length`, too long.
pub const TOO_LONG_CODE: &str = "d94b19cc-114f-4f44-9cc4-4138e80a87b9";

/// The message key of a blank value.
const NOT_BLANK_KEY: &str = "not.blank";
/// The message key of an address that is not one.
const EMAIL_KEY: &str = "email.invalid";

/// What a client sends to sign in.
#[derive(Clone, Deserialize, Validate, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = EmptyResponse::SignInDto)]
pub struct SignInBody {
    /// The e-mail address of the account.
    #[serde(default)]
    #[validate(
        custom(function = "email_is_valid"),
        custom(function = "not_blank"),
        custom(function = "not_too_long")
    )]
    #[schema(required = true, format = Email, min_length = 1, max_length = 255)]
    pub email: String,
    /// The password of the account.
    #[serde(default)]
    #[validate(custom(function = "not_blank"), custom(function = "not_too_long"))]
    #[schema(
        required = true,
        min_length = 1,
        max_length = 255,
        pattern = r"^[^\u0000]+$"
    )]
    pub password: String,
    /// Whether to stay signed in for longer.
    #[serde(default)]
    #[schema(default = false)]
    pub remember_me: bool,
}

impl std::fmt::Debug for SignInBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignInBody")
            .field("remember_me", &self.remember_me)
            .finish_non_exhaustive()
    }
}

fn violation(code: &'static str, message: String) -> ValidationError {
    ValidationError::new(code).with_message(Cow::Owned(message))
}

fn not_blank(value: &str) -> Result<(), ValidationError> {
    if value.is_empty() {
        Err(violation(NOT_BLANK_CODE, NOT_BLANK_KEY.to_owned()))
    } else {
        Ok(())
    }
}

fn not_too_long(value: &str) -> Result<(), ValidationError> {
    if value.chars().count() > MAX_LENGTH {
        Err(violation(
            TOO_LONG_CODE,
            // The key of the catalogue; the renderer names the limit of 255 and translates it.
            "length.max".to_owned(),
        ))
    } else {
        Ok(())
    }
}

fn email_is_valid(value: &str) -> Result<(), ValidationError> {
    if value.is_empty() || value.validate_email() {
        Ok(())
    } else {
        Err(violation(EMAIL_CODE, EMAIL_KEY.to_owned()))
    }
}

#[cfg(test)]
mod tests;
