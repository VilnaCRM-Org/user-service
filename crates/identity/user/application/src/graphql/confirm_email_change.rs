//! The mutation `confirmEmailChangeUser`, its input and its payload.

use async_graphql::{Context, Object};
use shared_application::http::ClientDetails;
use user_domain::email_change::RequestKind;

use crate::command::confirm_email_change::ConfirmEmailChange;
use crate::graphql::email_change::{settle, token_mutation};

token_mutation!(
    "ConfirmEmailChanges a User.",
    ConfirmEmailChangeUserInput("confirmEmailChangeUserInput"),
    ConfirmEmailChangeUserPayload("confirmEmailChangeUserPayload"),
    ConfirmEmailChangeUserPayloadData("confirmEmailChangeUserPayloadData")
);

/// The mutation field `confirmEmailChangeUser`.
///
/// Applies the e-mail change of the token that was mailed to the new address;
/// anybody who holds the token may call it.
#[derive(Debug, Default)]
pub struct ConfirmEmailChangeMutation;

#[Object]
impl ConfirmEmailChangeMutation {
    /// ConfirmEmailChanges a User.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot"
    )]
    #[graphql(name = "confirmEmailChangeUser")]
    async fn confirm_email_change_user(
        &self,
        ctx: &Context<'_>,
        input: ConfirmEmailChangeUserInput,
    ) -> async_graphql::Result<Option<ConfirmEmailChangeUserPayload>> {
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let id = settle(
            ctx,
            RequestKind::Confirm,
            &input.token,
            ConfirmEmailChange {
                token: input.token.clone(),
                client_address: client.ip_address,
            },
        )
        .await?;
        Ok(Some(ConfirmEmailChangeUserPayload {
            user: Some(ConfirmEmailChangeUserPayloadData { id }),
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

#[cfg(test)]
mod tests;
