//! Values of a request body: the key that a limiter needs (`email`, `client_id`,
//! `pendingSessionId`), found in a JSON or a form body the way the PHP service looked for them.
//!
//! A JSON body is searched depth first in the order it was written; a body that is not JSON is read as a
//! URL-encoded form. A value counts only when it is a non-empty string.

use serde_json::Value;

use super::text::form_pairs;

/// The JSON object or array of `body`, when it is one.
#[must_use]
pub fn decode(body: &str) -> Option<Value> {
    serde_json::from_str::<Value>(body.trim())
        .ok()
        .filter(|value| value.is_object() || value.is_array())
}

/// The first non-empty string under one of `keys`, at any depth. A GraphQL document in the
/// `query` member is searched first: an inline `key: "value"` argument, then `key: $variable`
/// resolved in `variables`.
#[must_use]
pub fn resolve(body: &str, keys: &[&str]) -> Option<String> {
    decode(body).map_or_else(
        || find_in_form(body, keys),
        |json| graphql_value(&json, keys).or_else(|| find(&json, keys)),
    )
}

/// The first non-empty string under one of `keys` at the top level of the body.
#[must_use]
pub fn resolve_top_level(body: &str, keys: &[&str]) -> Option<String> {
    decode(body).map_or_else(|| form_top_level(body, keys), |json| top_level(&json, keys))
}

/// The first non-empty string under one of `keys` in the object at `path` of a JSON body.
#[must_use]
pub fn resolve_nested(body: &str, path: &[&str], keys: &[&str]) -> Option<String> {
    let mut current = decode(body)?;
    for segment in path {
        current = current.get(segment)?.clone();
    }
    top_level(&current, keys)
}

fn non_empty(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn top_level(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| non_empty(value.get(key)))
}

fn find(value: &Value, keys: &[&str]) -> Option<String> {
    match value {
        Value::Object(map) => map.iter().find_map(|(key, child)| {
            if keys.contains(&key.as_str()) && non_empty(Some(child)).is_some() {
                non_empty(Some(child))
            } else {
                find(child, keys)
            }
        }),
        Value::Array(items) => items.iter().find_map(|child| find(child, keys)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    }
}

/// The first pair of the form, in order, whose name (or the last bracketed part of it, as PHP
/// nests `user[email]`) is one of `keys` and whose value is not empty.
fn find_in_form(body: &str, keys: &[&str]) -> Option<String> {
    form_pairs(body.trim())
        .into_iter()
        .find_map(|(name, value)| {
            (keys.contains(&leaf(&name)) && !value.is_empty()).then_some(value)
        })
}

/// The top-level pair of the form for the first of `keys` that has a non-empty value.
fn form_top_level(body: &str, keys: &[&str]) -> Option<String> {
    let pairs = form_pairs(body.trim());
    keys.iter().find_map(|key| {
        pairs
            .iter()
            .find_map(|(name, value)| (name == key && !value.is_empty()).then(|| value.clone()))
    })
}

/// `email` for `user[email]`, the name as it is otherwise.
fn leaf(name: &str) -> &str {
    name.strip_suffix(']')
        .and_then(|stem| stem.rsplit_once('['))
        .map_or(name, |(_, last)| last)
}

fn graphql_value(json: &Value, keys: &[&str]) -> Option<String> {
    let query = json.get("query")?.as_str()?;
    keys.iter()
        .find_map(|key| inline_argument(query, key))
        .or_else(|| {
            let variables = json.get("variables")?.as_object()?;
            keys.iter().find_map(|key| {
                let name = variable_argument(query, key)?;
                non_empty(variables.get(name))
            })
        })
}

const fn is_word(character: char) -> bool {
    character == '_' || character.is_ascii_alphanumeric()
}

/// The positions just after each whole-word occurrence of `key` in `query` that is followed by
/// optional whitespace and a colon, with the whitespace after the colon skipped.
fn after_colon<'q>(query: &'q str, key: &str) -> impl Iterator<Item = &'q str> {
    query.match_indices(key).filter_map(move |(start, _found)| {
        let before = query.get(..start)?.chars().next_back();
        if before.is_some_and(is_word) {
            return None;
        }
        let rest = query.get(start.checked_add(key.len())?..)?.trim_start();
        Some(rest.strip_prefix(':')?.trim_start())
    })
}

/// `key: "value"` with a non-empty value without quotes.
fn inline_argument(query: &str, key: &str) -> Option<String> {
    after_colon(query, key).find_map(|rest| {
        let value = rest.strip_prefix('"')?;
        let (text, _tail) = value.split_once('"')?;
        (!text.is_empty()).then(|| text.to_owned())
    })
}

/// `key: $name`: the name of the variable.
fn variable_argument<'q>(query: &'q str, key: &str) -> Option<&'q str> {
    after_colon(query, key).find_map(|rest| {
        let name = rest.strip_prefix('$')?;
        let length = name
            .char_indices()
            .find(|(_, character)| !is_word(*character))
            .map_or(name.len(), |(index, _)| index);
        let identifier = name.get(..length)?;
        let first = identifier.chars().next()?;
        (first == '_' || first.is_ascii_alphabetic()).then_some(identifier)
    })
}

#[cfg(test)]
mod tests;
