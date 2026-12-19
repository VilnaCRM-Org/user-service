//! The mutation `cancelEmailChangeUser`, its input and its payload.

use async_graphql::{Context, Object};
use user_domain::email_change::RequestKind;

use crate::command::cancel_email_change::CancelEmailChange;
use crate::graphql::email_change::{settle, token_mutation};

token_mutation!(
    "CancelEmailChanges a User.",
    CancelEmailChangeUserInput("cancelEmailChangeUserInput"),
    CancelEmailChangeUserPayload("cancelEmailChangeUserPayload"),
    CancelEmailChangeUserPayloadData("cancelEmailChangeUserPayloadData")
);

/// The mutation field `cancelEmailChangeUser`.
///
/// Withdraws the e-mail change of the token that was mailed to the old address;
/// anybody who holds the token may call it.
#[derive(Debug, Default)]
pub struct CancelEmailChangeMutation;

#[Object]
impl CancelEmailChangeMutation {
    /// CancelEmailChanges a User.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot"
    )]
    #[graphql(name = "cancelEmailChangeUser")]
    async fn cancel_email_change_user(
        &self,
        ctx: &Context<'_>,
        input: CancelEmailChangeUserInput,
    ) -> async_graphql::Result<Option<CancelEmailChangeUserPayload>> {
        let id = settle(
            ctx,
            RequestKind::Cancel,
            &input.token,
            CancelEmailChange {
                token: input.token.clone(),
            },
        )
        .await?;
        Ok(Some(CancelEmailChangeUserPayload {
            user: Some(CancelEmailChangeUserPayloadData { id }),
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

#[cfg(test)]
mod tests;
