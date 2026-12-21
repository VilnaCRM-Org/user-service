//! The rules of the passkey sign-up input, in the order and with the messages of the PHP validator
//! (`PasskeySignUpOptionsDto`, `PasskeySignUpCompleteDto` and their GraphQL inputs).
//!
//! Every field is checked even when another one failed, so a client sees all violations at once;
//! `Problem::validation_failed` sorts them. The e-mail address and the initials follow the rules
//! of the registration, which the PHP configuration repeats for the passkey DTO.

use serde_json::Value;
use shared_application::http::problem::Violation;

use crate::http::create_user::input::{
    CODE_BLANK, CODE_TOO_LONG, email_violations, initials_violations, too_long, violation,
};

/// The longest display name.
pub const MAX_DISPLAY_NAME: usize = 255;
/// The longest challenge identifier.
pub const MAX_CHALLENGE_ID: usize = 255;
/// The longest label.
pub const MAX_LABEL: usize = 100;

/// The code of the Symfony `Count` violation for a collection that is too small.
pub const CODE_TOO_FEW: &str = "bef8e338-6ae5-4caf-b8e2-50e7b0579e69";

/// The catalogue key of a collection without an element: the Symfony default of `Count` with one
/// element as its minimum.
const TOO_FEW_MESSAGE: &str = "count.min?limit=1";

/// The catalogue key of a label that is too long: `Length` with 100 characters as its maximum.
const LABEL_TOO_LONG: &str = "length.max?limit=100";

/// Checks the input of the first step.
///
/// # Errors
///
/// Every violation of the input, in the order of the properties.
pub fn check_options(
    email: &str,
    initials: &str,
    display_name: &str,
) -> Result<(), Vec<Violation>> {
    let mut found = email_violations(email, false);
    found.extend(initials_violations(initials).1);
    if display_name.chars().count() > MAX_DISPLAY_NAME {
        found.push(too_long("displayName"));
    }
    if found.is_empty() { Ok(()) } else { Err(found) }
}

/// Whether `credential` holds at least one member or element.
fn has_content(credential: &Value) -> bool {
    match credential {
        Value::Object(members) => !members.is_empty(),
        Value::Array(elements) => !elements.is_empty(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
    }
}

/// Checks the input of the second step.
///
/// # Errors
///
/// Every violation of the input, in the order of the properties.
pub fn check_complete(
    challenge_id: &str,
    credential: &Value,
    label: &str,
) -> Result<(), Vec<Violation>> {
    let mut found = Vec::new();
    if challenge_id.is_empty() {
        found.push(violation("challengeId", "not.blank", CODE_BLANK));
    }
    if challenge_id.chars().count() > MAX_CHALLENGE_ID {
        found.push(too_long("challengeId"));
    }
    if !has_content(credential) {
        found.push(violation("credential", TOO_FEW_MESSAGE, CODE_TOO_FEW));
    }
    if label.chars().count() > MAX_LABEL {
        found.push(violation("label", LABEL_TOO_LONG, CODE_TOO_LONG));
    }
    if found.is_empty() { Ok(()) } else { Err(found) }
}

#[cfg(test)]
mod tests;
