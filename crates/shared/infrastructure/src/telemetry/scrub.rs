//! The PII scrubber of the log lines (FR-19).
//!
//! The value under a sensitive key is replaced, whatever its type, and an e-mail address inside
//! any text is replaced too, so a message that names an address by mistake still leaks nothing.

use serde_json::{Map, Value};

/// What replaces a scrubbed value.
pub const REDACTED: &str = "[REDACTED]";

const SENSITIVE_WORDS: [&str; 5] = ["email", "password", "token", "secret", "authorization"];
const NOT_SENSITIVE_CODES: [&str; 3] = ["status_code", "error_code", "exit_code"];
const LOCAL_PART_SYMBOLS: &str = "._%+-";
const DOMAIN_SYMBOLS: &str = ".-";

/// Whether the value under `key` must not be written.
///
/// A key is sensitive when it is, or ends with, `email`, `password`, `token`, `secret` or
/// `authorization` (`access_token`, `newPassword`), or is `code` or ends with `code` after a
/// separator (`recovery_code`) unless it is a status, error or exit code.
#[must_use]
pub fn is_sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    if SENSITIVE_WORDS.iter().any(|word| key.ends_with(word)) {
        return true;
    }
    let ends_with_code = key == "code"
        || ["_code", ".code", "-code"]
            .iter()
            .any(|suffix| key.ends_with(suffix))
        || key.ends_with("twofactorcode");
    ends_with_code && !NOT_SENSITIVE_CODES.iter().any(|safe| key.ends_with(safe))
}

/// `value` with every sensitive value and every e-mail address replaced, objects and arrays
/// included.
#[must_use]
pub fn scrub_value(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(scrub_emails(&text)),
        Value::Array(items) => Value::Array(items.into_iter().map(scrub_value).collect()),
        Value::Object(members) => Value::Object(scrub_map(members)),
        other @ (Value::Null | Value::Bool(_) | Value::Number(_)) => other,
    }
}

/// `members` with every sensitive value replaced.
#[must_use]
pub fn scrub_map(members: Map<String, Value>) -> Map<String, Value> {
    members
        .into_iter()
        .map(|(key, value)| {
            let value = if is_sensitive_key(&key) {
                Value::String(REDACTED.to_owned())
            } else {
                scrub_value(value)
            };
            (key, value)
        })
        .collect()
}

/// `text` with every e-mail address replaced.
#[must_use]
pub fn scrub_emails(text: &str) -> String {
    let mut scrubbed = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        let (before, after) = rest.split_at(at);
        let local = before
            .chars()
            .rev()
            .take_while(|character| is_local_part(*character))
            .map(char::len_utf8)
            .sum::<usize>();
        let after = after.strip_prefix('@').unwrap_or(after);
        let domain = domain_length(after);
        if local == 0 || domain == 0 {
            scrubbed.push_str(before);
            scrubbed.push('@');
        } else {
            scrubbed.push_str(
                before
                    .get(..before.len().saturating_sub(local))
                    .unwrap_or_default(),
            );
            scrubbed.push_str(REDACTED);
        }
        rest = after
            .get(if local == 0 || domain == 0 { 0 } else { domain }..)
            .unwrap_or_default();
    }
    scrubbed.push_str(rest);
    scrubbed
}

fn is_local_part(character: char) -> bool {
    character.is_ascii_alphanumeric() || LOCAL_PART_SYMBOLS.contains(character)
}

/// Length in bytes of the domain at the start of `text`: labels joined by dots, with at least
/// one dot inside; a trailing dot belongs to the sentence, not to the domain.
fn domain_length(text: &str) -> usize {
    let candidate: String = text
        .chars()
        .take_while(|character| {
            character.is_ascii_alphanumeric() || DOMAIN_SYMBOLS.contains(*character)
        })
        .collect();
    let trimmed = candidate.trim_end_matches(['.', '-']);
    let has_inner_dot = trimmed
        .split_once('.')
        .is_some_and(|(label, tld)| !label.is_empty() && !tld.is_empty());
    if has_inner_dot { trimmed.len() } else { 0 }
}

#[cfg(test)]
mod tests;
