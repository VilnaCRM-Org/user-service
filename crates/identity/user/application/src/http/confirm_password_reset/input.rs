//! The rules of the token and the new password of a password-reset confirmation, in the order and
//! with the messages of the PHP validator (`ConfirmPasswordResetDto` and
//! `ConfirmPasswordResetMutationInput`).
//!
//! Both fields are checked even when the other failed, so a client sees every violation at once.
//! The REST body and the GraphQL input follow the same rules: not blank, at most 255 characters,
//! and for the password the policy of the registration (8 to 64 characters, a digit, an upper-case
//! letter).

use shared_application::http::problem::Violation;
use std::cmp::Ordering;
use user_domain::user::Password;
use user_domain::user::PasswordViolation;
use user_domain::user::password::MIN_LENGTH as PASSWORD_MIN;

use crate::http::create_user::input::{CODE_BLANK, CODE_REGEX, CODE_TOO_LONG, CODE_TOO_SHORT};

/// The longest token or password the first length rule accepts.
pub const MAX_TEXT: usize = 255;

/// The catalogue key of the `Length` message, whose text names the limit of 255 characters.
const TOO_LONG_KEY: &str = "length.max";

fn violation(path: &str, message: &str, code: &str) -> Violation {
    Violation {
        property_path: path.to_owned(),
        message: message.to_owned(),
        code: Some(code.to_owned()),
    }
}

fn blank(path: &str) -> Violation {
    violation(path, "not.blank", CODE_BLANK)
}

fn too_long(path: &str) -> Violation {
    violation(path, TOO_LONG_KEY, CODE_TOO_LONG)
}

fn token_violations(token: &str) -> Vec<Violation> {
    if token.is_empty() {
        return vec![blank("token")];
    }
    if token.chars().count() > MAX_TEXT {
        return vec![too_long("token")];
    }
    Vec::new()
}

fn password_violations(password: &str) -> Vec<Violation> {
    if password.is_empty() {
        return vec![blank("newPassword")];
    }
    let length = password.chars().count();
    let mut found = Vec::new();
    if length > MAX_TEXT {
        found.push(too_long("newPassword"));
    }
    if let Err(error) = Password::parse(password) {
        found.extend(
            error
                .violations()
                .iter()
                .map(|rule| password_rule(*rule, length)),
        );
    }
    found
}

fn password_rule(rule: PasswordViolation, length: usize) -> Violation {
    let code = match rule {
        PasswordViolation::Length => match length.cmp(&PASSWORD_MIN) {
            Ordering::Less => CODE_TOO_SHORT,
            Ordering::Equal | Ordering::Greater => CODE_TOO_LONG,
        },
        PasswordViolation::MissingNumber | PasswordViolation::MissingUppercase => CODE_REGEX,
    };
    violation("newPassword", rule.message_key(), code)
}

/// Checks the token and the new password against the rules.
///
/// # Errors
///
/// Every violation, the token's first.
pub fn check(token: &str, new_password: &str) -> Result<(), Vec<Violation>> {
    let mut found = token_violations(token);
    found.extend(password_violations(new_password));
    if found.is_empty() { Ok(()) } else { Err(found) }
}

#[cfg(test)]
mod tests;
