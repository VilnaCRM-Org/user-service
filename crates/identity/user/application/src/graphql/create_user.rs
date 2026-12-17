//! The mutation `createUser`.

use std::sync::Arc;

use async_graphql::{Context, InputObject, Object, SimpleObject};
use shared_application::graphql::problem_to_error;
use shared_domain::{CommandBus, QueryBus, UuidGenerator};

use crate::graphql::get_user::User;
use crate::http::create_user::input::RawRegistration;
use crate::http::create_user::register;

/// Creates a User.
#[derive(Debug, InputObject)]
#[graphql(name = "createUserInput")]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct CreateUserInput {
    pub client_mutation_id: Option<String>,
    pub email: String,
    pub initials: String,
    pub password: String,
}

/// Creates a User.
#[derive(Debug, SimpleObject)]
#[graphql(name = "createUserPayload")]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct CreateUserPayload {
    pub user: Option<User>,
    pub client_mutation_id: Option<String>,
}

/// The mutation field `createUser(input: createUserInput!)`: registers an account and queues its
/// confirmation mail. Anybody may call it.
#[derive(Debug, Default)]
pub struct CreateUserMutation;

#[Object]
impl CreateUserMutation {
    /// Creates a User.
    async fn create_user(
        &self,
        ctx: &Context<'_>,
        input: CreateUserInput,
    ) -> async_graphql::Result<Option<CreateUserPayload>> {
        let queries = ctx.data::<Arc<dyn QueryBus>>()?;
        let commands = ctx.data::<Arc<dyn CommandBus>>()?;
        let ids = ctx.data::<Arc<dyn UuidGenerator>>()?;
        let raw = RawRegistration {
            email: input.email,
            initials: input.initials,
            password: input.password,
        };
        let view = register(queries, commands, ids, &raw)
            .await
            .map_err(problem_to_error)?;
        Ok(Some(CreateUserPayload {
            user: Some(User::from(&view)),
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

#[cfg(test)]
mod tests;
