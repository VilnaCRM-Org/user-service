//! The only extractors a handler may use for path, query and body: their rejections are problems.

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, FromRequestParts, Path, Query, RawPathParams, Request};
use axum::http::request::Parts;
use serde::de::DeserializeOwned;
use validator::Validate;

use super::nul;
use super::problem::{Problem, Violation};

/// The 422 problem of `violations`, or `Ok` when there is none.
fn refuse(violations: Vec<Violation>) -> Result<(), Problem> {
    if violations.is_empty() {
        Ok(())
    } else {
        Err(Problem::validation_failed(violations))
    }
}

/// Reads the JSON body of `request` as a `T`; a string of the body that holds U+0000 is a 422
/// (see [`nul`]) once the body is known to be JSON of the right media type.
async fn read_json<S, T>(request: Request, state: &S) -> Result<T, Problem>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    let headers = request.headers().clone();
    let body = Bytes::from_request(request, state)
        .await
        .map_err(JsonRejection::from)?;
    let mut request = Request::new(Body::from(body.clone()));
    *request.headers_mut() = headers;
    let Json(value) = Json::<T>::from_request(request, state).await?;
    refuse(nul::json_violations(&body))?;
    Ok(value)
}

/// JSON body; a rejection is a problem document.
#[derive(Debug)]
pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = Problem;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        read_json(request, state).await.map(Self)
    }
}

/// Path parameters; a rejection is a problem document. A parameter that holds U+0000 is a 422.
#[derive(Debug)]
pub struct ApiPath<T>(pub T);

impl<S, T> FromRequestParts<S> for ApiPath<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Send,
{
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Path(value) = Path::<T>::from_request_parts(parts, state).await?;
        // The parameters were read above, so the raw ones are there; without them nothing is refused.
        let raw = RawPathParams::from_request_parts(parts, state).await.ok();
        refuse(
            raw.iter()
                .flat_map(RawPathParams::iter)
                .filter(|(_name, value)| nul::in_text(value))
                .map(|(name, _value)| nul::violation(name))
                .collect(),
        )?;
        Ok(Self(value))
    }
}

/// JSON body that passed `Validate`; every violation is reported in one 422 problem.
#[derive(Debug)]
pub struct ValidatedJson<T>(pub T);

impl<S, T> FromRequest<S> for ValidatedJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Validate,
{
    type Rejection = Problem;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        let value = read_json::<S, T>(request, state).await?;
        value.validate()?;
        Ok(Self(value))
    }
}

/// Query string that passed `Validate`; every violation is reported in one 422 problem.
#[derive(Debug)]
pub struct ValidatedQuery<T>(pub T);

impl<S, T> FromRequestParts<S> for ValidatedQuery<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Validate,
{
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Query(value) = Query::<T>::from_request_parts(parts, state).await?;
        refuse(nul::form_violations(parts.uri.query().unwrap_or_default()))?;
        value.validate()?;
        Ok(Self(value))
    }
}

#[cfg(test)]
mod tests;
