//! The rules of the registration input, in the order and with the messages of the PHP validator
//! (`UserRegisterDto` and `CreateUserMutationInput`).
//!
//! Every field is checked even when another one failed, so a client sees all violations at once;
//! `Problem::validation_failed` sorts them. The message of a violation is the key of the
//! `validators` catalogue, which the problem renderer translates into the language of the request.

use shared_application::http::problem::Violation;
use shared_domain::NormalizedEmail;
use std::cmp::Ordering;
use user_domain::user::password::MIN_LENGTH as PASSWORD_MIN;
use user_domain::user::{Initials, InitialsViolation, Password, PasswordViolation};

/// The longest e-mail address, initials text or password the first length rule accepts.
const MAX_TEXT: usize = 255;

/// The code of the Symfony `NotBlank` violation.
pub const CODE_BLANK: &str = "c1051bb4-d103-4f74-8988-acbcafc7fdc3";
/// The code of the Symfony `Email` violation.
pub const CODE_EMAIL: &str = "bd79c0ab-ddba-46cc-a703-a7a4b08de310";
/// The code of the Symfony `Length` violation for a text that is too short.
pub const CODE_TOO_SHORT: &str = "9ff3fdc4-b214-49db-8718-39c315e33d45";
/// The code of the Symfony `Length` violation for a text that is too long.
pub const CODE_TOO_LONG: &str = "d94b19cc-114f-4f44-9cc4-4138e80a87b9";
/// The code of the Symfony `Regex` violation.
pub const CODE_REGEX: &str = "de1e3db3-5ed4-4941-aae4-59f3667cc3a3";
/// The code of the violation of an address that is taken.
pub const CODE_TAKEN: &str = "EMAIL_ALREADY_REGISTERED";

/// The catalogue key of the first length rule, the default message of the Symfony `Length`.
const TOO_LONG_KEY: &str = "length.max";

/// What a client sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawRegistration {
    /// The address, as written.
    pub email: String,
    /// The initials, as written.
    pub initials: String,
    /// The password, as written.
    pub password: String,
    /// The version of the privacy text that the visitor accepted, when the client asked for it.
    pub accepted_privacy_version: Option<String>,
}

/// The input that satisfies every rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidRegistration {
    /// The address, as written.
    pub email: String,
    /// The initials.
    pub initials: Initials,
    /// The password.
    pub password: Password,
}

pub(crate) fn violation(path: &str, message: &str, code: &str) -> Violation {
    Violation {
        property_path: path.to_owned(),
        message: message.to_owned(),
        code: Some(code.to_owned()),
    }
}

pub(crate) fn blank(path: &str) -> Violation {
    violation(path, "not.blank", CODE_BLANK)
}

pub(crate) fn too_long(path: &str) -> Violation {
    violation(path, TOO_LONG_KEY, CODE_TOO_LONG)
}

pub(crate) fn email_violations(email: &str, taken: bool) -> Vec<Violation> {
    let mut found = Vec::new();
    let length = email.chars().count();
    if length > 0 && !is_email(email) {
        found.push(violation("email", "email.invalid", CODE_EMAIL));
    }
    if length == 0 {
        found.push(blank("email"));
    }
    if length > MAX_TEXT {
        found.push(too_long("email"));
    }
    if taken {
        found.push(violation("email", "email.not.unique", CODE_TAKEN));
    }
    found
}

/// Whether the text is an address as the `Email` constraint reads it: not trimmed and not changed.
fn is_email(text: &str) -> bool {
    text.trim() == text && NormalizedEmail::parse(text).is_ok()
}

pub(crate) fn initials_violations(initials: &str) -> (Option<Initials>, Vec<Violation>) {
    if initials.is_empty() {
        return (None, vec![blank("initials")]);
    }
    match Initials::parse(initials) {
        Ok(parsed) => (Some(parsed), Vec::new()),
        Err(error) => (
            None,
            error
                .violations()
                .iter()
                .flat_map(|rule| initials_rule(*rule))
                .collect(),
        ),
    }
}

fn initials_rule(rule: InitialsViolation) -> Vec<Violation> {
    match rule {
        InitialsViolation::TooLong => vec![
            too_long("initials"),
            violation("initials", rule.message_key(), CODE_TOO_LONG),
        ],
        InitialsViolation::StartsWithNumber | InitialsViolation::OnlySpaces => {
            vec![violation("initials", rule.message_key(), CODE_REGEX)]
        }
    }
}

fn password_violations(password: &str) -> (Option<Password>, Vec<Violation>) {
    if password.is_empty() {
        return (None, vec![blank("password")]);
    }
    let mut found = Vec::new();
    let length = password.chars().count();
    if length > MAX_TEXT {
        found.push(too_long("password"));
    }
    match Password::parse(password) {
        Ok(parsed) => (Some(parsed), found),
        Err(error) => {
            found.extend(
                error
                    .violations()
                    .iter()
                    .map(|rule| password_rule(*rule, length)),
            );
            (None, found)
        }
    }
}

pub(crate) fn password_rule(rule: PasswordViolation, length: usize) -> Violation {
    let code = match rule {
        PasswordViolation::Length => match length.cmp(&PASSWORD_MIN) {
            Ordering::Less => CODE_TOO_SHORT,
            Ordering::Equal | Ordering::Greater => CODE_TOO_LONG,
        },
        PasswordViolation::MissingNumber | PasswordViolation::MissingUppercase => CODE_REGEX,
    };
    violation("password", rule.message_key(), code)
}

/// Checks the input; `taken` says that another account owns the address.
///
/// # Errors
///
/// Every violation of the input, in no particular order.
pub fn check(raw: &RawRegistration, taken: bool) -> Result<ValidRegistration, Vec<Violation>> {
    let mut violations = email_violations(&raw.email, taken);
    let (initials, found) = initials_violations(&raw.initials);
    violations.extend(found);
    let (password, found) = password_violations(&raw.password);
    violations.extend(found);
    match (initials, password) {
        (Some(initials), Some(password)) if violations.is_empty() => Ok(ValidRegistration {
            email: raw.email.clone(),
            initials,
            password,
        }),
        _ => Err(violations),
    }
}

#[cfg(test)]
mod tests;
