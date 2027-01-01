//! The mutation `requestPasswordResetUser`, its input and its payload.

use std::sync::Arc;

use async_graphql::{Context, Object, SimpleObject};
use shared_application::graphql::problem_to_error;
use shared_application::http::ClientDetails;
use shared_domain::CommandBus;

use crate::graphql::get_user::User;
use crate::http::request_password_reset::input::MAX_GRAPHQL;
use crate::http::request_password_reset::request;

/// RequestPasswordResets a User.
#[expect(
    clippy::doc_markdown,
    reason = "the contract snapshot describes it with this literal sentence"
)]
#[derive(Debug)]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct RequestPasswordResetUserInput {
    pub client_mutation_id: Option<String>,
    pub email: String,
}

crate::graphql::input::input_object!(RequestPasswordResetUserInput, "requestPasswordResetUserInput", "RequestPasswordResets a User.", { client_mutation_id: Option<String> => "clientMutationId", email: String => "email" });

/// RequestPasswordResets a User.
#[expect(
    clippy::doc_markdown,
    reason = "the contract snapshot describes it with this literal sentence"
)]
#[derive(Debug, SimpleObject)]
#[graphql(name = "requestPasswordResetUserPayload")]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct RequestPasswordResetUserPayload {
    pub user: Option<User>,
    pub client_mutation_id: Option<String>,
}

/// The `requestPasswordResetUser` mutation, open to anybody.
///
/// It answers the same whether the address has an account or not.
#[derive(Debug, Default)]
pub struct RequestPasswordResetMutation;

#[Object]
impl RequestPasswordResetMutation {
    /// RequestPasswordResets a User.
    #[expect(
        clippy::doc_markdown,
        reason = "the contract snapshot describes it with this literal sentence"
    )]
    #[graphql(name = "requestPasswordResetUser")]
    async fn request_password_reset_user(
        &self,
        ctx: &Context<'_>,
        input: RequestPasswordResetUserInput,
    ) -> async_graphql::Result<Option<RequestPasswordResetUserPayload>> {
        let commands = ctx.data::<Arc<dyn CommandBus>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        request(commands, &client, &input.email, MAX_GRAPHQL)
            .await
            .map_err(problem_to_error)?;
        Ok(Some(RequestPasswordResetUserPayload {
            user: None,
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

#[cfg(test)]
mod tests;
