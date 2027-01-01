//! The mutation `signOutUser`, its input and its payload.

pub mod input;
pub mod payload;

use std::sync::Arc;

use async_graphql::{Context, Object};
use shared_application::graphql::problem_to_error;
use shared_application::http::ClientDetails;
use user_domain::access_token::{Principal, ROLE_USER};

use crate::command::sign_out::{SignOutFailure, SignOutHandler};
use crate::problem::access_denied;
use crate::problem::sign_out::of_sign_out;
pub use input::SignOutUserInput;
pub use payload::{SignOutUserPayload, SignOutUserPayloadData};

/// The mutation field `signOutUser(input: signOutUserInput!)`: revokes the session of the token.
#[derive(Debug, Default)]
pub struct SignOutMutation;

#[Object]
impl SignOutMutation {
    /// SignOuts a AuthPayload.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot, verbatim"
    )]
    #[graphql(name = "signOutUser")]
    async fn sign_out_user(
        &self,
        ctx: &Context<'_>,
        input: SignOutUserInput,
    ) -> async_graphql::Result<Option<SignOutUserPayload>> {
        let handler = ctx.data::<Arc<SignOutHandler>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let caller = ctx
            .data_opt::<Principal>()
            .ok_or_else(|| rejected(SignOutFailure::Unauthenticated))?;
        if !caller.has_role(ROLE_USER) {
            return Err(problem_to_error(access_denied()));
        }
        handler
            .sign_out(caller, &client.ip_address)
            .await
            .map_err(rejected)?;
        Ok(Some(SignOutUserPayload::of(input.client_mutation_id)))
    }
}

fn rejected(error: SignOutFailure) -> async_graphql::Error {
    problem_to_error(of_sign_out(error).into_problem())
}

#[cfg(test)]
mod tests;
