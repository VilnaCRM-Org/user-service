//! The query field `user(id)`, and the `User` type.

pub mod user;

use std::sync::Arc;

use async_graphql::{Context, ID, Object};
use shared_application::graphql::error::not_found;
use shared_application::graphql::problem_to_error;
use shared_application::http::problem::Problem;
use shared_domain::{BusError, QueryBus};
use user_domain::access_token::Principal;

use crate::error::UserReadError;
use crate::http::get_user::document::USER_IRI;
use crate::problem::of_read;
use crate::query::get_user::GetUser;
pub use user::User;

/// The identifier of the user that an IRI names, or `None` for any other text.
#[must_use]
pub fn identifier(iri: &str) -> Option<&str> {
    iri.strip_prefix(USER_IRI)
        .and_then(|rest| rest.strip_prefix('/'))
        .filter(|id| !id.is_empty())
}

/// The problem of a missing user: the message names the IRI the client sent in quotes, as API
/// Platform worded the missing item and as the message catalogue keeps it.
#[must_use]
pub(crate) fn missing_item(iri: &str) -> Problem {
    not_found(&format!("\"{iri}\""))
}

/// The query field `user(id: ID!)`: the record of the caller, `null` when nobody has the IRI, an
/// error for the record of another user.
#[derive(Debug, Default)]
pub struct GetUserQuery;

#[Object]
impl GetUserQuery {
    async fn user(&self, ctx: &Context<'_>, id: ID) -> async_graphql::Result<Option<User>> {
        let Some(id) = identifier(id.as_str()) else {
            return Ok(None);
        };
        let queries = ctx.data::<Arc<dyn QueryBus>>()?;
        let query = GetUser {
            id: id.to_owned(),
            caller: ctx.data_opt::<Principal>().cloned(),
        };
        match queries.ask(query).await {
            Ok(view) => Ok(Some(User::from(&view))),
            Err(BusError::Handler(UserReadError::NotFound)) => Ok(None),
            Err(error) => Err(problem_to_error(of_read(error))),
        }
    }
}

#[cfg(test)]
mod tests;
