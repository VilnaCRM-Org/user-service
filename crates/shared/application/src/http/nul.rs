//! Text that holds the NUL character (U+0000) is a validation error, never a server error.
//!
//! PostgreSQL stores neither a `text` value nor a `jsonb` string with U+0000 in it, so a write of
//! such a value fails inside the database and surfaces as a bare 500. PHP stored the text as it
//! came (its document store has no such limit) and checked nothing, so there is no PHP rule to
//! copy; the rule here is the only way to answer the client with a 422 that names the field.
//!
//! The functions find the text in the raw input: the extractors of [`super::extract`] call them
//! before a body, a query or a path parameter reaches a handler, and the GraphQL extension and
//! the token endpoint use the same rule for their own input.

use serde_json::Value;

use super::problem::Violation;
use crate::rate_limit::text::form_pairs;

/// The catalogue key of the message: the `validators` domain, in both languages.
pub const MESSAGE: &str = "text.nul";
/// The code of the violation; Symfony has no constraint for this, so the code is not a UUID.
pub const CODE: &str = "TEXT_CONTAINS_NUL";

/// The violation of the field at `path`.
#[must_use]
pub fn violation(path: &str) -> Violation {
    Violation {
        property_path: path.to_owned(),
        message: MESSAGE.to_owned(),
        code: Some(CODE.to_owned()),
    }
}

/// Whether `text` holds U+0000.
#[must_use]
pub fn in_text(text: &str) -> bool {
    text.contains('\0')
}

/// Whether the JSON text `body` spells U+0000 as an escape `\u0000`.
///
/// A raw NUL byte is no JSON, and every backslash of a JSON document starts an escape, so the
/// scan needs no state: a pair `\\` is skipped as a whole, any other backslash is checked for
/// the escape of U+0000. The check is a pre-filter: a hit says only that the body must be parsed
/// to find the field.
#[must_use]
pub fn json_may_have_nul(body: &[u8]) -> bool {
    let mut rest = body;
    while let Some(at) = rest.iter().position(|byte| *byte == b'\\') {
        let after = rest.get(at.saturating_add(1)..).unwrap_or_default();
        if after.starts_with(b"u0000") {
            return true;
        }
        rest = after.strip_prefix(b"\\").unwrap_or(after);
    }
    false
}

/// The violations of the JSON document `body`.
///
/// There is one for every string, and every member name, that holds U+0000, with the path of the
/// field. A body that is no JSON has none: the extractor answers it with its own 400.
#[must_use]
pub fn json_violations(body: &[u8]) -> Vec<Violation> {
    if !json_may_have_nul(body) {
        return Vec::new();
    }
    serde_json::from_slice::<Value>(body).map_or_default(|document| value_violations(&document))
}

/// The violations of `value`: see [`json_violations`].
#[must_use]
pub fn value_violations(value: &Value) -> Vec<Violation> {
    let mut found = Vec::new();
    walk(value, "", &mut found);
    found
}

fn walk(value: &Value, path: &str, found: &mut Vec<Violation>) {
    match value {
        Value::String(text) if in_text(text) => found.push(violation(path)),
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                walk(item, &format!("{path}[{index}]"), found);
            }
        }
        Value::Object(members) => {
            for (name, member) in members {
                if in_text(name) {
                    found.push(violation(path));
                }
                let child = if path.is_empty() {
                    name.clone()
                } else {
                    format!("{path}.{name}")
                };
                walk(member, &child, found);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// The violations of the GraphQL document `source`.
///
/// There is one, with the path `query`, when a string literal of it holds an escape that decodes
/// to U+0000 (`\u0000` or `\u{0}`). Comments and block strings take no escapes, so they are
/// skipped; a raw NUL cannot be in `source`, because the JSON body that carries it was already
/// checked.
#[must_use]
pub fn graphql_violations(source: &str) -> Vec<Violation> {
    if graphql_string_has_nul(source.as_bytes()) {
        vec![violation("query")]
    } else {
        Vec::new()
    }
}

/// Whether a string literal of the GraphQL document `rest` decodes to a text with U+0000.
fn graphql_string_has_nul(mut rest: &[u8]) -> bool {
    // Without closing quotes three quotes are an empty string and the start of another one, as they
    // are for the parser. No later block string has them then, so none is looked for.
    let mut blocks_close = true;
    while let Some((first, tail)) = rest.split_first() {
        let skipped = match first {
            b'#' => {
                let end = tail
                    .iter()
                    .position(|byte| matches!(byte, b'\n' | b'\r'))
                    .unwrap_or(tail.len());
                Some(tail.get(end..).unwrap_or_default())
            }
            b'"' => {
                let block = tail.strip_prefix(b"\"\"").filter(|_content| blocks_close);
                let after = block.and_then(skip_block_string);
                blocks_close &= block.is_none() || after.is_some();
                after.map_or_else(|| skip_string(tail), Some)
            }
            _ => Some(tail),
        };
        match skipped {
            Some(after) => rest = after,
            None => return true,
        }
    }
    false
}

/// What follows the block string whose content starts `rest`; the only escape of a block string
/// is `\"""`, which is no NUL. `None` when it has no closing quotes.
fn skip_block_string(mut rest: &[u8]) -> Option<&[u8]> {
    loop {
        if let Some(after) = rest.strip_prefix(b"\\\"\"\"") {
            rest = after;
        } else if let Some(after) = rest.strip_prefix(b"\"\"\"") {
            return Some(after);
        } else if let Some((_byte, after)) = rest.split_first() {
            rest = after;
        } else {
            return None;
        }
    }
}

/// What follows the string whose content starts `rest`, or `None` when an escape of it decodes
/// to U+0000.
fn skip_string(mut rest: &[u8]) -> Option<&[u8]> {
    loop {
        match rest.split_first() {
            None => return Some(rest),
            Some((b'"' | b'\n' | b'\r', after)) => return Some(after),
            Some((b'\\', escaped)) => {
                if escape_is_nul(escaped) {
                    return None;
                }
                rest = escaped.get(1..).unwrap_or_default();
            }
            Some((_byte, after)) => rest = after,
        }
    }
}

/// Whether `escaped`, the bytes after a backslash, spell `u0000` or `u{0...}`.
fn escape_is_nul(escaped: &[u8]) -> bool {
    escaped.strip_prefix(b"u").is_some_and(|code| {
        code.strip_prefix(b"{").map_or_else(
            || code.starts_with(b"0000"),
            |braced| {
                braced
                    .split(|byte| *byte == b'}')
                    .next()
                    .is_some_and(|digits| !digits.is_empty() && digits.iter().all(|d| *d == b'0'))
            },
        )
    })
}

/// The violations of a URL-encoded text (a query string or a form): one for every parameter
/// whose name or value, once decoded, holds U+0000; the path is the decoded name.
#[must_use]
pub fn form_violations(text: &str) -> Vec<Violation> {
    form_pairs(text)
        .into_iter()
        .filter(|(name, value)| in_text(name) || in_text(value))
        .map(|(name, _value)| violation(&name.replace('\0', "")))
        .collect()
}

#[cfg(test)]
mod tests;
