//! `GET /api/users`.
#![expect(
    unused_qualifications,
    reason = "the utoipa path macro qualifies the type of the `params` entry itself"
)]

pub mod hydra;

use std::sync::Arc;

use axum::extract::{OriginalUri, State};
use axum::http::HeaderMap;
use axum::response::Response;
use serde::Deserialize;
use shared_application::http::{Problem, ValidatedQuery};
use shared_domain::QueryBus;
use utoipa::IntoParams;
use validator::Validate;

use crate::http::caller::Caller;
use crate::http::get_user::document::{Format, UserOutput};
use crate::problem::of_read;
use crate::query::list_users::ListUsers;
use hydra::Page;

/// The items of a page when the client does not say.
pub const DEFAULT_ITEMS_PER_PAGE: u32 = 30;

/// The query parameters of the collection.
///
/// The query-parameter rules of the pipeline answer 400 for an unknown or malformed parameter
/// before the handler runs; the checks here keep the bounds of the contract in the type.
#[derive(Debug, Deserialize, Validate, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ListParams {
    /// The collection page number
    #[validate(range(min = 1))]
    #[param(minimum = 1, default = 1, value_type = Option<usize>)]
    #[serde(default, deserialize_with = "saturating_page")]
    pub page: Option<u64>,
    /// The number of items per page
    #[validate(range(min = 1, max = 100))]
    #[param(minimum = 1, maximum = 100, default = 30, value_type = Option<usize>)]
    pub items_per_page: Option<u32>,
    /// Enable or disable partial pagination
    #[param(value_type = Option<bool>)]
    pub partial: Option<String>,
}

/// The largest page number, `PHP_INT_MAX`.
const LARGEST_PAGE: u64 = i64::MAX.cast_unsigned();

/// Reads the page number as PHP's `(int)` cast reads a numeric string: a number past the largest
/// integer (`PHP_INT_MAX`, `i64::MAX`) saturates there, so a page nobody can reach is an empty
/// page and not a malformed request. The pipeline in front of the handler saturates at the same
/// value.
fn saturating_page<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let text = Option::<String>::deserialize(deserializer)?;
    text.map(|text| match text.parse::<u64>() {
        Ok(page) => Ok(page.min(LARGEST_PAGE)),
        Err(_) if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) => {
            Ok(LARGEST_PAGE)
        }
        Err(error) => Err(serde::de::Error::custom(error)),
    })
    .transpose()
}

/// Returns the users the caller may see: the record of the caller, in a page.
///
/// # Errors
///
/// 406 for a format other than JSON and JSON-LD, 400 for a page outside the bounds, 403 for a
/// caller without the user role.
#[utoipa::path(
    get,
    path = "/users",
    operation_id = "api_users_get_collection",
    tag = "User",
    summary = "Retrieves the collection of User resources.",
    description = "Retrieves the collection of User resources.",
    params(ListParams),
    responses(
        (status = 200, description = "Users returned", body = [UserOutput], content_type = "application/json"),
        (status = 400, description = "Bad request", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Access denied", body = Problem, content_type = "application/problem+json"),
        (status = 406, description = "Not acceptable", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
        (status = "default", description = "Problem response.", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn list_users(
    State(queries): State<Arc<dyn QueryBus>>,
    Caller(principal): Caller,
    ValidatedQuery(params): ValidatedQuery<ListParams>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
) -> Result<Response, Problem> {
    let format = Format::negotiate(&headers)?;
    let own = queries
        .ask(ListUsers {
            caller: Some(principal),
        })
        .await
        .map_err(of_read)?;
    let page = Page::new(
        params.page.unwrap_or(1),
        params.items_per_page.unwrap_or(DEFAULT_ITEMS_PER_PAGE),
    );
    let members: Vec<UserOutput> = own.iter().map(UserOutput::from).collect();
    Ok(match format {
        Format::Json => format.respond(&page.cut(&members)),
        Format::JsonLd => format.respond(&page.collection(&uri, &members)),
    })
}

#[cfg(test)]
mod tests;
