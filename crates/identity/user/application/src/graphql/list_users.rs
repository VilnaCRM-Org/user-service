//! The query field `users(first, last, before, after)`.

use std::sync::Arc;

use async_graphql::{Context, Object};
use shared_application::graphql::{CursorConnection, PageArgs, cursor, problem_to_error};
use shared_domain::QueryBus;
use user_domain::access_token::Principal;

use crate::graphql::get_user::User;
use crate::problem::of_read;
use crate::query::list_users::ListUsers;

/// The query field `users`: a Relay connection of the records the caller may see, which is the
/// caller's own.
#[derive(Debug, Default)]
pub struct ListUsersQuery;

#[Object]
#[expect(
    clippy::too_many_arguments,
    reason = "the four arguments of a cursor connection plus the context of the expansion"
)]
impl ListUsersQuery {
    async fn users(
        &self,
        ctx: &Context<'_>,
        #[graphql(desc = "Returns the first n elements from the list.")] first: Option<i32>,
        #[graphql(desc = "Returns the last n elements from the list.")] last: Option<i32>,
        #[graphql(
            desc = "Returns the elements in the list that come before the specified cursor."
        )]
        before: Option<String>,
        #[graphql(desc = "Returns the elements in the list that come after the specified cursor.")]
        after: Option<String>,
    ) -> async_graphql::Result<Option<CursorConnection<User>>> {
        let queries = ctx.data::<Arc<dyn QueryBus>>()?;
        let own = queries
            .ask(ListUsers {
                caller: ctx.data_opt::<Principal>().cloned(),
            })
            .await
            .map_err(|error| problem_to_error(of_read(error)))?;
        let total = u64::try_from(own.len()).unwrap_or(u64::MAX);
        let args = PageArgs {
            first,
            last,
            before,
            after,
        };
        let window = cursor::window(&args, total).map_err(problem_to_error)?;
        let skipped = usize::try_from(window.start).unwrap_or(usize::MAX);
        let shown = usize::try_from(window.len()).unwrap_or(usize::MAX);
        let items = own
            .iter()
            .skip(skipped)
            .take(shown)
            .map(User::from)
            .collect();
        Ok(Some(CursorConnection::new(items, window, total)))
    }
}

#[cfg(test)]
mod tests;
