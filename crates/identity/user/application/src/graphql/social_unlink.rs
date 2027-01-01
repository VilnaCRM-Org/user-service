//! The mutation `unlinkSocialIdentityUser`, its input and its payload
//! (`UnlinkSocialIdentityMutationResolver`).
//!
//! The caller and the session come from the access token; a request without a token is refused
//! before the resolver runs. The payload is the success payload of an `AuthPayload`.

use std::sync::Arc;

use async_graphql::Context;
use shared_application::graphql::problem_to_error;
use shared_application::http::ClientDetails;
use shared_domain::CommandBus;
use user_domain::access_token::Principal;

use crate::command::social_unlink::UnlinkSocialIdentity;
use crate::graphql::two_factor::payload::{AuthFields, payload};
use crate::problem::access_denied;
use crate::problem::social_identity::of_unlink;

/// UnlinkSocialIdentitys a AuthPayload.
#[expect(
    missing_docs,
    clippy::doc_markdown,
    reason = "the fields stay without doc comments and the description is the one of the contract snapshot"
)]
pub struct UnlinkSocialIdentityUserInput {
    pub client_mutation_id: Option<String>,
    pub provider: String,
    pub two_factor_code: Option<String>,
}

crate::graphql::input::input_object!(UnlinkSocialIdentityUserInput, "unlinkSocialIdentityUserInput", "UnlinkSocialIdentitys a AuthPayload.", { client_mutation_id: Option<String> => "clientMutationId", provider: String => "provider", two_factor_code: Option<String> => "twoFactorCode" });

impl std::fmt::Debug for UnlinkSocialIdentityUserInput {
    /// Leaves the code out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UnlinkSocialIdentityUserInput")
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

payload!(
    UnlinkSocialIdentityUserPayloadData,
    "unlinkSocialIdentityUserPayloadData",
    UnlinkSocialIdentityUserPayload,
    "unlinkSocialIdentityUserPayload",
    "UnlinkSocialIdentitys a AuthPayload."
);

/// The mutation field `unlinkSocialIdentityUser(input: unlinkSocialIdentityUserInput!)`: removes a
/// provider from the account of the caller.
#[derive(Debug, Default)]
pub struct SocialUnlinkMutation;

#[async_graphql::Object]
impl SocialUnlinkMutation {
    /// UnlinkSocialIdentitys a AuthPayload.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot"
    )]
    #[graphql(name = "unlinkSocialIdentityUser")]
    async fn unlink_social_identity_user(
        &self,
        ctx: &Context<'_>,
        input: UnlinkSocialIdentityUserInput,
    ) -> async_graphql::Result<Option<UnlinkSocialIdentityUserPayload>> {
        let commands = ctx.data::<Arc<dyn CommandBus>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let caller = ctx
            .data_opt::<Principal>()
            .cloned()
            .ok_or_else(|| problem_to_error(access_denied()))?;
        commands
            .dispatch(UnlinkSocialIdentity {
                caller,
                provider: input.provider,
                two_factor_code: input.two_factor_code,
                client_address: client.ip_address,
            })
            .await
            .map_err(|error| problem_to_error(of_unlink(error)))?;
        Ok(Some(UnlinkSocialIdentityUserPayload::of(
            AuthFields::success(),
            input.client_mutation_id,
        )))
    }
}

#[cfg(test)]
mod tests;
