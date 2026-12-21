//! The GraphQL transport: `POST /api/graphql` and the development explorer (AD-18).

use std::convert::Infallible;
use std::future::{Future, ready};

use axum::Json;
use axum::extract::{FromRequestParts, State};
use axum::http::StatusCode;
use axum::http::header::CONTENT_SECURITY_POLICY;
use axum::http::request::Parts;
use axum::response::{Html, IntoResponse as _, Response};
use serde_json::{Map, Value};
use shared_application::http::{ApiJson, ClientDetails, Problem, nul};
use shared_application::i18n::RequestLocale;
use user_domain::access_token::Principal;

use crate::graphql::schema::ApiSchema;

/// Policy of the explorer page: the one third-party origin it loads from, and nothing else.
pub const EXPLORER_CONTENT_SECURITY_POLICY: &str = "default-src 'none'; script-src https://unpkg.com 'unsafe-inline'; style-src https://unpkg.com 'unsafe-inline'; img-src data:; font-src data:; connect-src 'self'; frame-ancestors 'none'";

const EXPLORER_PAGE: &str = include_str!("explorer.html");

/// The principal that the authentication layer verified, if there is one: `/api/graphql` is open to
/// anybody, so the resolvers decide what an anonymous caller may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaybePrincipal(pub Option<Principal>);

impl<S: Send + Sync> FromRequestParts<S> for MaybePrincipal {
    type Rejection = Infallible;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(Ok(Self(parts.extensions.get::<Principal>().cloned())))
    }
}

/// Executes one GraphQL operation.
///
/// The body must be a JSON object with a string member `query`; operation errors are part of the
/// 200 response.
///
/// # Errors
///
/// The 422 problem when the body is not a GraphQL request or a string of it holds U+0000. A body that is not JSON, has the wrong
/// media type or is too large is rejected by the extractor with its own problem.
pub async fn execute(
    State(schema): State<ApiSchema>,
    RequestLocale(locale): RequestLocale,
    client: ClientDetails,
    MaybePrincipal(principal): MaybePrincipal,
    ApiJson(body): ApiJson<Map<String, Value>>,
) -> Result<Json<async_graphql::Response>, Problem> {
    let request = to_request(body).ok_or_else(|| {
        Problem::new(StatusCode::UNPROCESSABLE_ENTITY)
            .with_detail("The request body is not a GraphQL request.")
    })?;
    refuse_nul(&request)?;
    let request = request.data(locale).data(client);
    let request = match principal {
        Some(principal) => request.data(principal),
        None => request,
    };
    let mut response = schema.execute(request).await;
    for error in &mut response.errors {
        error.message = one_line(&error.message);
    }
    Ok(Json(response))
}

/// The message of a syntax error without the parser's ASCII-art dump (` --> 1:2`, the quoted line and a `^---` marker):
/// `Syntax Error: <what was expected>`. Any other message is returned unchanged.
fn one_line(message: &str) -> String {
    if !(message.contains(" --> ") && message.contains("^---")) {
        return message.to_owned();
    }
    let expected = message
        .lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix("= "))
        .unwrap_or("the query is not valid");
    format!("Syntax Error: {expected}")
}

/// The 422 problem when a string literal of the document decodes to U+0000, which PostgreSQL
/// cannot store; the same character in a variable is refused by the body extractor.
fn refuse_nul(request: &async_graphql::Request) -> Result<(), Problem> {
    let violations = nul::graphql_violations(&request.query);
    if violations.is_empty() {
        Ok(())
    } else {
        Err(Problem::validation_failed(violations))
    }
}

/// The request for a body that has a string member `query` and otherwise converts.
fn to_request(body: Map<String, Value>) -> Option<async_graphql::Request> {
    if !body.get("query").is_some_and(Value::is_string) {
        return None;
    }
    serde_json::from_value(Value::Object(body)).ok()
}

/// The development explorer page with its own content security policy.
pub async fn explorer() -> Response {
    (
        [(CONTENT_SECURITY_POLICY, EXPLORER_CONTENT_SECURITY_POLICY)],
        Html(EXPLORER_PAGE),
    )
        .into_response()
}

#[cfg(test)]
mod tests;
