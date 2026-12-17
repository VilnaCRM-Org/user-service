//! The rules of the e-mail address of a request for a password reset, in the order and with the
//! messages of the PHP validator (`RequestPasswordResetDto` and
//! `RequestPasswordResetMutationInput`).
//!
//! The REST body allows 254 characters and the GraphQL input 255, as in PHP; the address is
//! checked as written, so an address with a space around it is invalid.

use shared_application::http::problem::Violation;
use shared_domain::NormalizedEmail;

use crate::http::create_user::input::{CODE_BLANK, CODE_EMAIL, CODE_TOO_LONG};

/// The longest address of the REST body.
pub const MAX_REST: usize = 254;

/// The longest address of the GraphQL input.
pub const MAX_GRAPHQL: usize = 255;

/// The catalogue key of the `Length` message, whose text names the limit of 255 characters.
const TOO_LONG_KEY: &str = "length.max";

fn violation(message: String, code: &str) -> Violation {
    Violation {
        property_path: "email".to_owned(),
        message,
        code: code.to_owned(),
    }
}

/// The message of a text that is longer than `max`: the catalogue key when the limit is the one
/// of the catalogue, the sentence of the Symfony default for any other.
fn too_long(max: usize) -> Violation {
    let message = if max == MAX_GRAPHQL {
        TOO_LONG_KEY.to_owned()
    } else {
        format!("This value is too long. It should have {max} characters or less.")
    };
    violation(message, CODE_TOO_LONG)
}

/// Whether the text is an address as the `Email` constraint reads it: not trimmed and not changed.
fn is_email(text: &str) -> bool {
    text.trim() == text && NormalizedEmail::parse(text).is_ok()
}

/// Checks `email` against the rules, with `max` as the longest length.
///
/// # Errors
///
/// Every violation, in the order of the rules.
pub fn check(email: &str, max: usize) -> Result<(), Vec<Violation>> {
    let length = email.chars().count();
    let mut found = Vec::new();
    if length > 0 && !is_email(email) {
        found.push(violation("email.invalid".to_owned(), CODE_EMAIL));
    }
    if length == 0 {
        found.push(violation("not.blank".to_owned(), CODE_BLANK));
    }
    if length > max {
        found.push(too_long(max));
    }
    if found.is_empty() { Ok(()) } else { Err(found) }
}

#[cfg(test)]
mod tests;
