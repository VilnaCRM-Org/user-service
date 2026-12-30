//! The GraphQL operation of a request: the query, its variables and the operation name, taken
//! from the body alone when it is JSON, as the handler does. The other bodies, which the handler
//! refuses, are read as the PHP service reads them.

use std::collections::BTreeMap;

use async_graphql::Value;
use serde_json::Value as Json;

use super::super::request::RequestFacts;
use super::super::text::{form_pairs, form_value};

/// The query, variables and operation name of a request.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Parameters {
    /// The document, when the request has one.
    pub query: Option<String>,
    /// The variables of the operation, by name.
    pub variables: BTreeMap<String, Value>,
    /// The name of the operation to run.
    pub operation_name: Option<String>,
}

/// The parameters of the request, or `None` when it has a body that cannot carry any (a form without
/// an operation, or a `multipart/form-data` body that is not JSON).
#[must_use]
pub(super) fn resolve(facts: &RequestFacts<'_>) -> Option<Parameters> {
    let from_url = from_url(facts.query);
    if facts.method() != "POST" {
        return Some(from_url);
    }
    // The handler decides by the content type whether it reads the body, and it never reads the URL
    // then. A JSON body is therefore counted whatever type it claims, and alone.
    if let Some(body) = json_object(facts.body) {
        return Some(apply(Parameters::default(), &body));
    }
    let media_type = media_type(facts.content_type);
    match media_type.as_str() {
        "application/graphql" => Some(Parameters {
            query: Some(facts.body.to_owned()),
            ..from_url
        }),
        "application/x-www-form-urlencoded" => Some(apply(
            from_url,
            &json_object(&form_value(facts.body, "operations")?)?,
        )),
        "multipart/form-data" => None,
        _ => Some(from_url),
    }
}

fn media_type(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

fn from_url(query: &str) -> Parameters {
    let pairs = form_pairs(query);
    let get = |name: &str| {
        pairs
            .iter()
            .find_map(|(key, value)| (key == name).then(|| value.clone()))
    };
    Parameters {
        query: get("query"),
        variables: get("variables")
            .map_or_else(BTreeMap::new, |text| variables_of(&Json::String(text))),
        operation_name: get("operationName"),
    }
}

/// The JSON document when it is an object or a list.
fn json_object(text: &str) -> Option<Json> {
    serde_json::from_str::<Json>(text)
        .ok()
        .filter(|value| value.is_object() || value.is_array())
}

/// The members of the data that are present and not null replace those of the URL.
fn apply(url: Parameters, data: &Json) -> Parameters {
    let present = |key: &str| data.get(key).filter(|value| !value.is_null());
    Parameters {
        query: present("query").map_or(url.query, text_of),
        variables: present("variables").map_or(url.variables, variables_of),
        operation_name: present("operationName").map_or(url.operation_name, text_of),
    }
}

fn text_of(value: &Json) -> Option<String> {
    value.as_str().map(str::to_owned)
}

/// The variables: an object, or a text that holds one; anything else is no variables.
fn variables_of(value: &Json) -> BTreeMap<String, Value> {
    let decoded = if let Json::String(text) = value {
        serde_json::from_str::<Json>(text).unwrap_or(Json::Null)
    } else {
        value.clone()
    };
    if let Json::Object(map) = decoded {
        map.into_iter()
            .map(|(name, value)| (name, Value::from_json(value).unwrap_or(Value::Null)))
            .collect()
    } else {
        BTreeMap::new()
    }
}

#[cfg(test)]
mod tests;
