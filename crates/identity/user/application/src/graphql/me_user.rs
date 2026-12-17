//! The query field `meUser`.

use std::sync::Arc;

use async_graphql::{Context, Object};
use shared_application::graphql::problem_to_error;
use shared_domain::QueryBus;
use user_domain::access_token::Principal;

use crate::graphql::get_user::User;
use crate::problem::of_read;
use crate::query::me_user::MeUser;

/// The query field `meUser`: the account of the token, `null` when it is gone. The identity
/// comes from the token and never from an argument.
#[derive(Debug, Default)]
pub struct MeUserQuery;

#[Object]
impl MeUserQuery {
    async fn me_user(&self, ctx: &Context<'_>) -> async_graphql::Result<Option<User>> {
        let queries = ctx.data::<Arc<dyn QueryBus>>()?;
        let view = queries
            .ask(MeUser {
                caller: ctx.data_opt::<Principal>().cloned(),
            })
            .await
            .map_err(|error| problem_to_error(of_read(error)))?;
        Ok(view.as_ref().map(User::from))
    }
}

#[cfg(test)]
mod tests;
