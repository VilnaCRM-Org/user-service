//! The mutation `confirmPasswordResetUser`, its input and its payload.

use std::sync::Arc;

use async_graphql::{Context, Object, SimpleObject};
use shared_application::graphql::problem_to_error;
use shared_application::http::ClientDetails;
use shared_domain::CommandBus;

use crate::graphql::get_user::User;
use crate::http::confirm_password_reset::confirm;

/// ConfirmPasswordResets a User.
#[expect(
    clippy::doc_markdown,
    reason = "the contract snapshot describes it with this literal sentence"
)]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct ConfirmPasswordResetUserInput {
    pub client_mutation_id: Option<String>,
    pub token: String,
    pub new_password: String,
}

crate::graphql::input::input_object!(ConfirmPasswordResetUserInput, "confirmPasswordResetUserInput", "ConfirmPasswordResets a User.", { client_mutation_id: Option<String> => "clientMutationId", token: String => "token", new_password: String => "newPassword" });

impl std::fmt::Debug for ConfirmPasswordResetUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmPasswordResetUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .finish_non_exhaustive()
    }
}

/// ConfirmPasswordResets a User.
#[expect(
    clippy::doc_markdown,
    reason = "the contract snapshot describes it with this literal sentence"
)]
#[derive(Debug, SimpleObject)]
#[graphql(name = "confirmPasswordResetUserPayload")]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct ConfirmPasswordResetUserPayload {
    pub user: Option<User>,
    pub client_mutation_id: Option<String>,
}

/// The `confirmPasswordResetUser` mutation, open to anybody who holds a reset token.
#[derive(Debug, Default)]
pub struct ConfirmPasswordResetMutation;

#[Object]
impl ConfirmPasswordResetMutation {
    /// ConfirmPasswordResets a User.
    #[expect(
        clippy::doc_markdown,
        reason = "the contract snapshot describes it with this literal sentence"
    )]
    #[graphql(name = "confirmPasswordResetUser")]
    async fn confirm_password_reset_user(
        &self,
        ctx: &Context<'_>,
        input: ConfirmPasswordResetUserInput,
    ) -> async_graphql::Result<Option<ConfirmPasswordResetUserPayload>> {
        let commands = ctx.data::<Arc<dyn CommandBus>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        confirm(commands, &client, &input.token, &input.new_password)
            .await
            .map_err(problem_to_error)?;
        Ok(Some(ConfirmPasswordResetUserPayload {
            user: None,
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

#[cfg(test)]
mod tests;
