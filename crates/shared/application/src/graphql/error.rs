//! Problems as GraphQL errors: `extensions.code` and `extensions.status` as PHP gave them.

use std::sync::Arc;

use async_graphql::indexmap::IndexMap;
use async_graphql::{Error, ErrorExtensionValues, Name, Value};

use axum::http::StatusCode;
use shared_domain::Arg;

use crate::http::{Problem, Violation};

/// `extensions.code` of a constraint violation.
pub const VALIDATION_FAILED: &str = "VALIDATION_FAILED";
/// `extensions.code` of an error without a code of its own that the service did not expect.
pub const INTERNAL_SERVER_ERROR: &str = "INTERNAL_SERVER_ERROR";
/// Message of an error the service did not expect, until it is translated (`error.internal`).
pub const INTERNAL_MESSAGE: &str = "Internal server error";

/// The code of an error that has none of its own, from its status.
#[must_use]
pub const fn default_code(status: u16) -> &'static str {
    match status {
        400 => "BAD_REQUEST",
        401 => "UNAUTHORIZED",
        403 => "FORBIDDEN",
        404 => "NOT_FOUND",
        409 => "CONFLICT",
        422 => "UNPROCESSABLE_ENTITY",
        429 => "TOO_MANY_REQUESTS",
        500..=599 => INTERNAL_SERVER_ERROR,
        _ => "CLIENT_ERROR",
    }
}

/// The GraphQL error of a problem.
///
/// Its `extensions` carry `code` (`VALIDATION_FAILED` with the `violations` for a 422 that has
/// some, else the code of the problem, else the code of its status) and `status`. A server error
/// never shows its detail. The problem travels in the `source` of the error, so that
/// [`Finalize`](super::finalize::Finalize) can translate the message.
#[must_use]
pub fn problem_to_error(problem: Problem) -> Error {
    let mut extensions = ErrorExtensionValues::default();
    extensions.set("code", code_of(&problem));
    extensions.set("status", i32::from(problem.status));
    if !problem.violations.is_empty() {
        extensions.set("violations", violations_value(&problem.violations));
    }
    Error {
        message: message_of(&problem),
        source: Some(Arc::new(problem)),
        extensions: Some(extensions),
    }
}

/// The 404 problem of a missing GraphQL item: `error.not.found.graphql` with the IRI, code
/// `USER_NOT_FOUND` for an IRI under `/users/`, else `NOT_FOUND`.
#[must_use]
pub fn not_found(iri: &str) -> Problem {
    let code = if iri.contains("/users/") {
        "USER_NOT_FOUND"
    } else {
        "NOT_FOUND"
    };
    Problem::translated(
        StatusCode::NOT_FOUND,
        "error.not.found.graphql",
        vec![("id", Arg::from(iri))],
    )
    .with_code(code)
}

/// The code of the problem.
#[must_use]
pub fn code_of(problem: &Problem) -> &'static str {
    if problem.violations.is_empty() {
        problem
            .code()
            .unwrap_or_else(|| default_code(problem.status))
    } else {
        VALIDATION_FAILED
    }
}

fn message_of(problem: &Problem) -> String {
    if problem.status >= 500 {
        INTERNAL_MESSAGE.to_owned()
    } else {
        problem
            .detail
            .clone()
            .unwrap_or_else(|| problem.displayed_title().to_owned())
    }
}

/// The `violations` extension: a list of `{propertyPath, message, code}`.
#[must_use]
pub fn violations_value(violations: &[Violation]) -> Value {
    Value::List(violations.iter().map(violation_value).collect())
}

fn violation_value(violation: &Violation) -> Value {
    let code = violation
        .code
        .as_ref()
        .map_or(Value::Null, |code| Value::String(code.clone()));
    let members = [
        (
            "propertyPath",
            Value::String(violation.property_path.clone()),
        ),
        ("message", Value::String(violation.message.clone())),
        ("code", code),
    ];
    Value::Object(
        members
            .into_iter()
            .map(|(name, value)| (Name::new(name), value))
            .collect::<IndexMap<_, _>>(),
    )
}

#[cfg(test)]
mod tests;
