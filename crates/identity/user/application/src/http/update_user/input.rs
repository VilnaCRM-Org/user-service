//! The rules of the update input and its resolution into the values of the command.
//!
//! The order and the messages are those of the PHP validator (`UserPatchDto`, `UserPutDto` and
//! `UpdateUserMutationInput`).
//!
//! The three operations share the rules and differ in which fields are required:
//!
//! - `PUT` requires the address, the initials and both passwords;
//! - `PATCH` takes the fields that are present and leaves the others as they are;
//! - the mutation takes the fields that are not null, and names the current password `password`.
//!
//! Every field is checked even when another one failed, so a client sees all violations at once;
//! `Problem::validation_failed` sorts them. The message of a violation is the key of the
//! `validators` catalogue, which the problem renderer translates into the language of the request.

use axum::http::StatusCode;
use shared_application::http::{Problem, nul, problem::Violation};
use user_domain::user::{Initials, Password};

use crate::http::create_user::input::{
    CODE_REGEX, CODE_TOO_LONG, blank, email_violations, initials_violations, password_rule,
    too_long, violation,
};

/// The longest second-factor code.
const MAX_CODE: usize = 32;
/// The longest new password.
const MAX_NEW_PASSWORD: usize = 64;
/// The longest current password.
const MAX_OLD_PASSWORD: usize = 255;
/// The catalogue key of the maximum length of a new password.
const NEW_PASSWORD_TOO_LONG: &str = "length.max?limit=64";
/// The catalogue key of the maximum length of a second-factor code.
const CODE_TOO_LONG_KEY: &str = "length.max?limit=32";

/// Which operation the input belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// `PUT`: the address, the initials and both passwords are required.
    Replace,
    /// `PATCH`: a field that is absent or null is left as it is.
    Patch,
    /// The mutation `updateUser`: a field that is null is left as it is.
    Mutation,
}

impl Mode {
    const fn old_password_path(self) -> &'static str {
        match self {
            Self::Mutation => "password",
            Self::Replace | Self::Patch => "oldPassword",
        }
    }

    /// Whether a field that is absent breaks the rules: `PUT` requires every field.
    const fn requires_all(self) -> bool {
        matches!(self, Self::Replace)
    }

    /// Whether an address or initials that are present and empty break the rules: `PATCH` reads
    /// them as a 400 after the validation, the others as a blank value.
    const fn empty_text_is_blank(self) -> bool {
        !matches!(self, Self::Patch)
    }
}

/// A member of a `PATCH` body, which keeps the difference between an absent member and a null one.
#[derive(Clone, PartialEq, Eq, Default)]
pub enum Field {
    /// The body has no such member.
    #[default]
    Absent,
    /// The member is an explicit null.
    Null,
    /// The member is a string.
    Value(String),
}

impl Field {
    /// The string, if the member is one.
    #[must_use]
    pub fn value(&self) -> Option<String> {
        match self {
            Self::Value(text) => Some(text.clone()),
            Self::Absent | Self::Null => None,
        }
    }

    /// Whether the member is an explicit null.
    #[must_use]
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }
}

impl std::fmt::Debug for Field {
    /// Prints the state, never the string: it may be a password.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Absent => "Absent",
            Self::Null => "Null",
            Self::Value(_) => "Value(..)",
        })
    }
}

impl<'de> serde::Deserialize<'de> for Field {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Option::<String>::deserialize(deserializer).map(|text| text.map_or(Self::Null, Self::Value))
    }
}

/// What a client sent: `None` is a field that is absent or null.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Sent {
    /// The address.
    pub email: Option<String>,
    /// The initials.
    pub initials: Option<String>,
    /// The current password.
    pub old_password: Option<String>,
    /// The new password.
    pub new_password: Option<String>,
    /// The second-factor code.
    pub two_factor_code: Option<String>,
}

impl std::fmt::Debug for Sent {
    /// Prints nothing: the passwords and the code stay out of every log line.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Sent").finish_non_exhaustive()
    }
}

/// The values of the command, resolved from what was sent.
#[derive(Clone, PartialEq, Eq)]
pub struct Resolved {
    /// The address to apply; `None` keeps the current one.
    pub email: Option<String>,
    /// The initials to apply; `None` keeps the current ones.
    pub initials: Option<Initials>,
    /// The new password.
    pub new_password: Option<String>,
    /// The current password.
    pub old_password: Option<String>,
    /// The second-factor code.
    pub two_factor_code: Option<String>,
}

impl std::fmt::Debug for Resolved {
    /// Prints nothing: the passwords and the code stay out of every log line.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Resolved").finish_non_exhaustive()
    }
}

/// The text that is not empty.
fn filled(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|text| !text.is_empty())
}

/// The characters that the PCRE class of the PHP rule treats as white space.
const fn is_blank_character(character: char) -> bool {
    matches!(
        character,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// The characters of the PHP `trim`.
const fn is_php_trimmed(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r' | '\0' | '\u{0B}')
}

/// The blank violation of a required field that is absent or empty, or of an optional field that
/// is present and empty when `empty_is_blank` says so.
fn missing(
    mode: Mode,
    path: &str,
    value: Option<&String>,
    empty_is_blank: bool,
) -> Option<Violation> {
    let broken = value.map_or_else(
        || mode.requires_all(),
        |text| text.is_empty() && (mode.requires_all() || empty_is_blank),
    );
    broken.then(|| blank(path))
}

fn email_rules(mode: Mode, sent: &Sent, taken: bool) -> Vec<Violation> {
    if let Some(blank) = missing(
        mode,
        "email",
        sent.email.as_ref(),
        mode.empty_text_is_blank(),
    ) {
        return vec![blank];
    }
    filled(sent.email.as_ref()).map_or_else(Vec::new, |email| email_violations(email, taken))
}

fn initials_rules(mode: Mode, sent: &Sent) -> Vec<Violation> {
    if let Some(blank) = missing(
        mode,
        "initials",
        sent.initials.as_ref(),
        mode.empty_text_is_blank(),
    ) {
        return vec![blank];
    }
    filled(sent.initials.as_ref()).map_or_else(Vec::new, |initials| initials_violations(initials).1)
}

fn old_password_rules(mode: Mode, sent: &Sent) -> Vec<Violation> {
    let path = mode.old_password_path();
    if let Some(blank) = missing(mode, path, sent.old_password.as_ref(), true) {
        return vec![blank];
    }
    let Some(password) = filled(sent.old_password.as_ref()) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    if password.chars().count() > MAX_OLD_PASSWORD {
        found.push(too_long(path));
    }
    if password.chars().all(is_blank_character) {
        found.push(violation(path, "not.blank", CODE_REGEX));
    }
    found
}

fn new_password_rules(mode: Mode, sent: &Sent) -> Vec<Violation> {
    if let Some(blank) = missing(mode, "newPassword", sent.new_password.as_ref(), true) {
        return vec![blank];
    }
    let Some(password) = filled(sent.new_password.as_ref()) else {
        return Vec::new();
    };
    let length = password.chars().count();
    let mut found = Vec::new();
    if mode != Mode::Mutation && length > MAX_NEW_PASSWORD {
        found.push(violation(
            "newPassword",
            NEW_PASSWORD_TOO_LONG,
            CODE_TOO_LONG,
        ));
    }
    if let Err(error) = Password::parse(password) {
        found.extend(error.violations().iter().map(|rule| {
            let mut broken = password_rule(*rule, length);
            "newPassword".clone_into(&mut broken.property_path);
            broken
        }));
    }
    found
}

fn code_rules(sent: &Sent) -> Vec<Violation> {
    let Some(code) = sent.two_factor_code.as_deref() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    if code.chars().count() > MAX_CODE {
        found.push(violation("twoFactorCode", CODE_TOO_LONG_KEY, CODE_TOO_LONG));
    }
    // The contract gives the code the pattern `^[^\u0000]*$`; the step-up reads the code only for an account with
    // two-factor authentication, so a code that holds U+0000 would otherwise be accepted for any other account.
    if nul::in_text(code) {
        found.push(nul::violation("twoFactorCode"));
    }
    found
}

/// Checks what was sent; `email_taken` says that another account owns the address.
///
/// # Errors
///
/// Every violation of the input, in no particular order.
pub fn check(mode: Mode, sent: &Sent, email_taken: bool) -> Result<(), Vec<Violation>> {
    let mut violations = email_rules(mode, sent, email_taken);
    violations.extend(initials_rules(mode, sent));
    violations.extend(old_password_rules(mode, sent));
    violations.extend(new_password_rules(mode, sent));
    violations.extend(code_rules(sent));
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// The 400 problem of a field that must not be null or blank.
fn refused(field: &str, what: &str) -> Problem {
    Problem::new(StatusCode::BAD_REQUEST).with_detail(format!("{field} must not be {what}."))
}

/// The initials of an input that passed [`check`]: as written for `PUT` and the mutation.
fn initials_of(text: &str) -> Option<Initials> {
    Initials::parse(text).ok()
}

/// Resolves the input of `PUT` or of the mutation, which passed [`check`].
#[must_use]
pub fn resolve(sent: Sent) -> Resolved {
    Resolved {
        email: filled(sent.email.as_ref()).map(str::to_owned),
        initials: filled(sent.initials.as_ref()).and_then(initials_of),
        new_password: sent.new_password.filter(|password| !password.is_empty()),
        old_password: sent.old_password,
        two_factor_code: sent.two_factor_code,
    }
}

/// The address of a `PATCH` as the PHP resolver reads it: trimmed, and in lower case when it is a
/// valid address.
fn patch_email(text: &str) -> Result<String, Problem> {
    let trimmed = text.trim_matches(is_php_trimmed);
    if trimmed.is_empty() {
        Err(refused("email", "blank"))
    } else {
        Ok(trimmed.to_lowercase())
    }
}

/// The initials of a `PATCH`: trimmed, and then checked as the policy reads them.
fn patch_initials(text: &str) -> Result<Initials, Problem> {
    let trimmed = text.trim_matches(is_php_trimmed);
    if trimmed.is_empty() {
        return Err(refused("initials", "blank"));
    }
    let (parsed, violations) = initials_violations(trimmed);
    parsed.ok_or_else(|| Problem::validation_failed(violations))
}

/// Resolves the input of a `PATCH`, which passed [`check`].
///
/// An explicit null of the address, the initials or the new password (`first_null` names the first
/// one) is a 400, as is a blank address or blank initials once trimmed.
///
/// # Errors
///
/// The 400 problem of a null or blank field, in the order of the PHP checks: the nulls first.
pub fn resolve_patch(sent: Sent, first_null: Option<&str>) -> Result<Resolved, Problem> {
    if let Some(field) = first_null {
        return Err(refused(field, "null"));
    }
    Ok(Resolved {
        email: sent.email.as_deref().map(patch_email).transpose()?,
        initials: sent.initials.as_deref().map(patch_initials).transpose()?,
        new_password: sent
            .new_password
            .map(|password| password.trim_matches(is_php_trimmed).to_owned()),
        old_password: sent.old_password,
        two_factor_code: sent.two_factor_code,
    })
}

#[cfg(test)]
mod tests;
