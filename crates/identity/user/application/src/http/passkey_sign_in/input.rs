//! The rules of the passkey sign-in input, in the order and with the messages of the PHP validator
//! (`PasskeySignInOptionsDto`, `PasskeySignInCompleteDto` and their GraphQL inputs).

use serde_json::Value;
use shared_application::http::problem::Violation;

use crate::http::create_user::input::email_violations;
use crate::http::passkey_sign_up::input::check_complete as check_credential;

/// Checks the input of the first step.
///
/// # Errors
///
/// Every violation of the input.
pub fn check_options(email: &str) -> Result<(), Vec<Violation>> {
    let found = email_violations(email, false);
    if found.is_empty() { Ok(()) } else { Err(found) }
}

/// Checks the input of the second step: the rules of the challenge identifier and of the
/// credential are those of the sign-up, which has no label to check here.
///
/// # Errors
///
/// Every violation of the input, in the order of the properties.
pub fn check_complete(challenge_id: &str, credential: &Value) -> Result<(), Vec<Violation>> {
    check_credential(challenge_id, credential, "")
}

#[cfg(test)]
mod tests;
