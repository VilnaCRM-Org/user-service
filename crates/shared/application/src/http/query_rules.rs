//! The query-parameter rules of the user collection (PHP `QueryParameterValidationListener`).

use axum::extract::{Query, Request};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};

use super::problem::Problem;

const USERS_PATH: &str = "/api/users";
const ALLOWED: [&str; 3] = ["page", "itemsPerPage", "partial"];
const MAX_ITEMS_PER_PAGE: i64 = 100;

const TITLE_UNKNOWN: &str = "Invalid query parameter";
const TITLE_PAGINATION: &str = "Invalid pagination value";
const TITLE_PARTIAL: &str = "Invalid partial pagination value";
const DETAIL_PAGINATION: &str = "Page and itemsPerPage must be greater than or equal to 1.";
const DETAIL_PARTIAL: &str = "The partial parameter must be either true or false.";

/// Answers the 400 problem of the first violated rule of `/api/users`, in the order: unknown
/// parameter, `page`, `itemsPerPage`, `partial`.
pub async fn validate_query(request: Request, next: Next) -> Response {
    if request.uri().path() == USERS_PATH {
        let pairs = Query::<Vec<(String, String)>>::try_from_uri(request.uri())
            .map_or_default(|query| query.0);
        if let Some(problem) = violation(&pairs) {
            return problem.into_response();
        }
    }
    next.run(request).await
}

fn violation(pairs: &[(String, String)]) -> Option<Problem> {
    unknown(pairs)
        .or_else(|| pagination(pairs, "page", i64::MAX))
        .or_else(|| pagination(pairs, "itemsPerPage", MAX_ITEMS_PER_PAGE))
        .or_else(|| partial(pairs))
}

fn bad_request(title: &'static str, detail: String) -> Problem {
    Problem::titled(StatusCode::BAD_REQUEST, title).with_detail(detail)
}

fn name_of(key: &str) -> &str {
    key.split_once('[').map_or(key, |(name, _rest)| name)
}

fn unknown(pairs: &[(String, String)]) -> Option<Problem> {
    let mut names: Vec<&str> = Vec::new();
    for (key, _value) in pairs {
        let name = name_of(key);
        if !ALLOWED.contains(&name) && !names.contains(&name) {
            names.push(name);
        }
    }
    (!names.is_empty()).then(|| {
        bad_request(
            TITLE_UNKNOWN,
            format!("Unknown query parameter(s): {}", names.join(", ")),
        )
    })
}

fn pagination(pairs: &[(String, String)], name: &str, largest: i64) -> Option<Problem> {
    pairs
        .iter()
        .find(|(key, _value)| name_of(key) == name)
        .filter(|(key, value)| key != name || !positive(value, largest))
        .map(|_pair| bad_request(TITLE_PAGINATION, DETAIL_PAGINATION.to_owned()))
}

/// Whether `value` is a positive integer not above `largest`: only digits (PHP `ctype_digit`),
/// and a number past `PHP_INT_MAX` saturates there as PHP's `(int)` cast of a numeric string does.
fn positive(value: &str, largest: i64) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && (1..=largest).contains(&value.parse::<i64>().unwrap_or(i64::MAX))
}

fn partial(pairs: &[(String, String)]) -> Option<Problem> {
    pairs
        .iter()
        .find(|(key, _value)| name_of(key) == "partial")
        .filter(|(key, value)| key != "partial" || !is_boolean(value))
        .map(|_pair| bad_request(TITLE_PARTIAL, DETAIL_PARTIAL.to_owned()))
}

fn is_boolean(value: &str) -> bool {
    let word = value.trim().to_ascii_lowercase();
    word == "true" || word == "false"
}

#[cfg(test)]
mod tests;
