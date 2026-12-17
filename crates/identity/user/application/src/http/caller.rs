//! The authenticated caller of a handler.

use std::future::{Future, ready};

use axum::extract::FromRequestParts;
use axum::http::header::WWW_AUTHENTICATE;
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use shared_application::http::Problem;
use user_domain::access_token::Principal;

/// The detail of the 401 document.
const AUTHENTICATION_REQUIRED: &str = "Authentication required.";

/// The principal that the authentication layer verified and put in the extensions of the request.
///
/// A handler that takes it answers 401 with the `Bearer` challenge when there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller(pub Principal);

impl<S: Send + Sync> FromRequestParts<S> for Caller {
    type Rejection = Response;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(
            parts
                .extensions
                .get::<Principal>()
                .cloned()
                .map(Self)
                .ok_or_else(unauthorized),
        )
    }
}

fn unauthorized() -> Response {
    let mut response = Problem::blank(StatusCode::UNAUTHORIZED)
        .with_detail(AUTHENTICATION_REQUIRED)
        .into_response();
    response
        .headers_mut()
        .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

#[cfg(test)]
mod tests;
