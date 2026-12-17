//! The rules of a two-factor code in a request (`ConfirmTwoFactorDto`, `DisableTwoFactorDto`).

use std::borrow::Cow;

use user_domain::two_factor::recovery_code::is_valid_format;
use user_domain::two_factor::totp::is_totp_code;
use validator::ValidationError;

/// Symfony `NotBlank`.
pub const NOT_BLANK_CODE: &str = "c1051bb4-d103-4f74-8988-acbcafc7fdc3";
/// Symfony `Regex`.
pub const REGEX_CODE: &str = "de1e3db3-5ed4-4941-aae4-59f3667cc3a3";

/// The message key of a blank value.
const NOT_BLANK_KEY: &str = "not.blank";
/// The message key of a code of the wrong shape; the PHP catalogue has no text for it, so the key
/// is what the client reads.
const INVALID_CODE_KEY: &str = "two.factor.code.invalid";

fn violation(code: &'static str, key: &'static str) -> ValidationError {
    ValidationError::new(code).with_message(Cow::Borrowed(key))
}

/// A code is not blank.
///
/// # Errors
///
/// A violation of `NotBlank` for an empty text.
pub fn not_blank(value: &str) -> Result<(), ValidationError> {
    if value.is_empty() {
        Err(violation(NOT_BLANK_CODE, NOT_BLANK_KEY))
    } else {
        Ok(())
    }
}

/// A blank value or six digits: the rule of the confirmation (`/^\d{6}$/`, which the Symfony
/// `Regex` does not apply to a blank value).
///
/// # Errors
///
/// A violation of `Regex` for any other text.
pub fn totp_code(value: &str) -> Result<(), ValidationError> {
    if value.is_empty() || is_totp_code(value) {
        Ok(())
    } else {
        Err(violation(REGEX_CODE, INVALID_CODE_KEY))
    }
}

/// A blank value, six digits or a recovery code `XXXX-XXXX`: the rule of disabling.
///
/// # Errors
///
/// A violation of `Regex` for any other text.
pub fn totp_or_recovery_code(value: &str) -> Result<(), ValidationError> {
    if value.is_empty() || is_totp_code(value) || is_valid_format(value) {
        Ok(())
    } else {
        Err(violation(REGEX_CODE, INVALID_CODE_KEY))
    }
}

#[cfg(test)]
mod tests;
