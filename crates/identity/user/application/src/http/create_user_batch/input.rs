//! The rules of a batch registration, in the order of the PHP validators
//! (`CreateUserBatchConstraintValidator`, then the `All(Collection(...))` rules of each entry).
//!
//! The rules of the batch come first and stop the check: they need neither the database nor a
//! hash. Only when the batch is well formed are the entries checked, and then every entry reports
//! all its violations at once, with the rules of a single registration.

use std::collections::HashSet;

use axum::http::StatusCode;
use serde_json::{Map, Value};
use shared_application::http::Problem;
use shared_application::http::problem::Violation;

use crate::http::create_user::input::{RawRegistration, ValidRegistration, check};

/// The code of the Symfony `Collection` violation of a field that is missing.
pub const CODE_MISSING_FIELD: &str = "2fa2158c-2a7f-484b-98aa-975522539ff8";
/// The code of the Symfony `Collection` violation of a field that is not expected.
pub const CODE_UNEXPECTED_FIELD: &str = "7703c766-b5d5-4cef-ace7-ae0dd82304e9";

/// The catalogue key of a field that is missing: the `Collection` message of Symfony.
pub const MESSAGE_MISSING_FIELD: &str = "field.missing";
/// The catalogue key of a field that is not expected.
pub const MESSAGE_UNEXPECTED_FIELD: &str = "field.unexpected";
/// The detail of the 400 problem of an entry whose initials or password are not text.
pub const DETAIL_NOT_TEXT: &str =
    "Batch user payload must contain string email, initials, and password fields.";

const KEY_EMPTY: &str = "batch.empty";
const KEY_TOO_LARGE: &str = "batch.too_large";
const KEY_MISSING_EMAIL: &str = "batch.email.missing";
const KEY_DUPLICATE_EMAIL: &str = "batch.email.duplicate";

fn batch_violation(message: &str) -> Violation {
    Violation {
        property_path: "users".to_owned(),
        message: message.to_owned(),
        code: None,
    }
}

/// The address of an entry as the batch rules read it: trimmed and in lower case, `None` for an
/// entry that is no object, has no text `email` or only blanks.
fn resolve_email(entry: &Value) -> Option<String> {
    let email = entry.as_object()?.get("email")?.as_str()?.trim();
    (!email.is_empty()).then(|| email.to_lowercase())
}

/// Checks the batch itself: it has entries, not more than `max`, each with an address and no
/// address twice.
///
/// # Errors
///
/// The violations of the batch, which stop the check of the entries.
pub fn check_shape(users: &[Value], max: usize) -> Result<(), Vec<Violation>> {
    if users.is_empty() {
        return Err(vec![batch_violation(KEY_EMPTY)]);
    }
    if users.len() > max {
        return Err(vec![batch_violation(&format!("{KEY_TOO_LARGE}?max={max}"))]);
    }
    let emails: Vec<Option<String>> = users.iter().map(resolve_email).collect();
    let mut found = Vec::new();
    if emails.iter().any(Option::is_none) {
        found.push(batch_violation(KEY_MISSING_EMAIL));
    }
    let present: Vec<&String> = emails.iter().flatten().collect();
    if present.iter().collect::<HashSet<_>>().len() != present.len() {
        found.push(batch_violation(KEY_DUPLICATE_EMAIL));
    }
    if found.is_empty() { Ok(()) } else { Err(found) }
}

/// A member of an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Field {
    Missing,
    Text(String),
    Other,
}

impl Field {
    fn of(entry: &Map<String, Value>, name: &str) -> Self {
        match entry.get(name) {
            None => Self::Missing,
            Some(Value::String(text)) => Self::Text(text.clone()),
            Some(_other) => Self::Other,
        }
    }
}

/// One entry of the batch, whose address is known to be text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    email: String,
    initials: Field,
    password: Field,
    unexpected: Vec<String>,
}

/// The entries of a batch that passed [`check_shape`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entries(Vec<Entry>);

impl Entries {
    /// Reads the entries.
    #[must_use]
    pub fn read(users: &[Value]) -> Self {
        Self(
            users
                .iter()
                .filter_map(Value::as_object)
                .map(|entry| Entry {
                    email: entry
                        .get("email")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    initials: Field::of(entry, "initials"),
                    password: Field::of(entry, "password"),
                    unexpected: entry
                        .keys()
                        .filter(|key| !matches!(key.as_str(), "email" | "initials" | "password"))
                        .cloned()
                        .collect(),
                })
                .collect(),
        )
    }

    /// The number of entries.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there is no entry.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The addresses as written, in the order of the entries.
    pub fn emails(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|entry| entry.email.as_str())
    }
}

/// A text that satisfies every rule, for a field whose own violation is reported elsewhere.
const PLACEHOLDER_INITIALS: &str = "x";
const PLACEHOLDER_PASSWORD: &str = "Passw0rd1";

fn text_or<'a>(field: &'a Field, placeholder: &'a str) -> &'a str {
    match field {
        Field::Text(text) => text,
        Field::Missing | Field::Other => placeholder,
    }
}

fn field_violation(index: usize, name: &str, message: &str, code: &str) -> Violation {
    Violation {
        property_path: format!("users[{index}].{name}"),
        message: message.to_owned(),
        code: Some(code.to_owned()),
    }
}

/// Checks every entry with the rules of a single registration; `taken[i]` says that an account
/// owns the address of entry `i`.
///
/// # Errors
///
/// The 422 problem with the violations of all entries; the 400 problem when no rule is broken but
/// an entry carries initials or a password that is not text.
pub fn check_entries(entries: &Entries, taken: &[bool]) -> Result<Vec<ValidRegistration>, Problem> {
    let mut violations = Vec::new();
    let mut valid = Vec::with_capacity(entries.len());
    let mut not_text = false;
    for (index, (entry, taken)) in entries.0.iter().zip(taken).enumerate() {
        for (name, field) in [("initials", &entry.initials), ("password", &entry.password)] {
            match field {
                Field::Missing => violations.push(field_violation(
                    index,
                    name,
                    MESSAGE_MISSING_FIELD,
                    CODE_MISSING_FIELD,
                )),
                Field::Other => not_text = true,
                Field::Text(_) => {}
            }
        }
        violations.extend(entry.unexpected.iter().map(|name| {
            field_violation(index, name, MESSAGE_UNEXPECTED_FIELD, CODE_UNEXPECTED_FIELD)
        }));
        let raw = RawRegistration {
            email: entry.email.clone(),
            initials: text_or(&entry.initials, PLACEHOLDER_INITIALS).to_owned(),
            password: text_or(&entry.password, PLACEHOLDER_PASSWORD).to_owned(),
            accepted_privacy_version: None,
        };
        match check(&raw, *taken) {
            Ok(registration) => valid.push(registration),
            Err(found) => violations.extend(found.into_iter().map(|violation| Violation {
                property_path: format!("users[{index}].{}", violation.property_path),
                ..violation
            })),
        }
    }
    if !violations.is_empty() {
        return Err(Problem::validation_failed(violations));
    }
    if not_text {
        return Err(Problem::new(StatusCode::BAD_REQUEST).with_detail(DETAIL_NOT_TEXT));
    }
    Ok(valid)
}

#[cfg(test)]
mod tests;
