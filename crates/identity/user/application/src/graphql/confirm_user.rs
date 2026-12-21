//! The mutation `confirmUser`.

use std::sync::Arc;

use async_graphql::{Context, Object, SimpleObject};
use shared_application::graphql::problem_to_error;
use shared_domain::{CommandBus, QueryBus};

use crate::graphql::get_user::User;
use crate::http::confirm_user::confirm;

/// Confirms a User.
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct ConfirmUserInput {
    pub client_mutation_id: Option<String>,
    pub token: String,
}

crate::graphql::input::input_object!(ConfirmUserInput, "confirmUserInput", "Confirms a User.", { client_mutation_id: Option<String> => "clientMutationId", token: String => "token" });

impl std::fmt::Debug for ConfirmUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .finish_non_exhaustive()
    }
}

/// Confirms a User.
#[derive(Debug, SimpleObject)]
#[graphql(name = "confirmUserPayload")]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct ConfirmUserPayload {
    pub user: Option<User>,
    pub client_mutation_id: Option<String>,
}

/// The mutation field `confirmUser(input: confirmUserInput!)`: confirms the account that the token
/// of the mail belongs to. Anybody who holds the token may call it.
#[derive(Debug, Default)]
pub struct ConfirmUserMutation;

#[Object]
impl ConfirmUserMutation {
    /// Confirms a User.
    async fn confirm_user(
        &self,
        ctx: &Context<'_>,
        input: ConfirmUserInput,
    ) -> async_graphql::Result<Option<ConfirmUserPayload>> {
        let queries = ctx.data::<Arc<dyn QueryBus>>()?;
        let commands = ctx.data::<Arc<dyn CommandBus>>()?;
        let view = confirm(queries, commands, &input.token)
            .await
            .map_err(problem_to_error)?;
        Ok(Some(ConfirmUserPayload {
            user: Some(User::from(&view)),
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

#[cfg(test)]
mod tests;
