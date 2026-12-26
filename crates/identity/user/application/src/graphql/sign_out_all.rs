//! The mutation `signOutAllUser`, its input and its payload.

pub mod input;
pub mod payload;

use std::sync::Arc;

use async_graphql::{Context, Object};
use shared_application::graphql::problem_to_error;
use shared_application::http::ClientDetails;
use user_domain::access_token::{Principal, ROLE_USER};

use crate::command::sign_out::SignOutFailure;
use crate::command::sign_out_all::SignOutAllHandler;
use crate::problem::access_denied;
use crate::problem::sign_out::of_sign_out;
pub use input::SignOutAllUserInput;
pub use payload::{SignOutAllUserPayload, SignOutAllUserPayloadData};

/// The mutation field `signOutAllUser(input: signOutAllUserInput!)`: revokes every session of the user.
#[derive(Debug, Default)]
pub struct SignOutAllMutation;

#[Object]
impl SignOutAllMutation {
    /// SignOutAlls a AuthPayload.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot, verbatim"
    )]
    #[graphql(name = "signOutAllUser")]
    async fn sign_out_all_user(
        &self,
        ctx: &Context<'_>,
        input: SignOutAllUserInput,
    ) -> async_graphql::Result<Option<SignOutAllUserPayload>> {
        let handler = ctx.data::<Arc<SignOutAllHandler>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let caller = ctx
            .data_opt::<Principal>()
            .ok_or_else(|| rejected(SignOutFailure::Unauthenticated))?;
        if !caller.has_role(ROLE_USER) {
            return Err(problem_to_error(access_denied()));
        }
        handler
            .sign_out_all(caller, &client.ip_address)
            .await
            .map_err(rejected)?;
        Ok(Some(SignOutAllUserPayload::of(input.client_mutation_id)))
    }
}

fn rejected(error: SignOutFailure) -> async_graphql::Error {
    problem_to_error(of_sign_out(error).into_problem())
}

#[cfg(test)]
mod tests;
