//! The mutation `signInUser`, its input and its payload.

pub mod input;
pub mod payload;

use std::sync::Arc;

use async_graphql::{Context, Object};
use shared_application::graphql::problem_to_error;
use shared_application::http::{ClientDetails, Problem};
use validator::Validate as _;

use crate::command::sign_in::{SignInHandler, SignInRequest};
use crate::problem::sign_in::of_sign_in;
pub use input::SignInUserInput;
pub use payload::{SignInUserPayload, SignInUserPayloadData};

/// The mutation field `signInUser(input: signInUserInput!)`.
#[derive(Debug, Default)]
pub struct SignInMutation;

#[Object]
impl SignInMutation {
    /// SignIns a AuthPayload.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot, verbatim"
    )]
    #[graphql(name = "signInUser")]
    async fn sign_in_user(
        &self,
        ctx: &Context<'_>,
        input: SignInUserInput,
    ) -> async_graphql::Result<Option<SignInUserPayload>> {
        let handler = ctx.data::<Arc<SignInHandler>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let echoed = input.client_mutation_id.clone();
        let body = input.into_body();
        body.validate()
            .map_err(|errors| problem_to_error(Problem::from(errors)))?;
        let request = SignInRequest::of_body(body, client);
        let signed_in = handler
            .sign_in(&request)
            .await
            .map_err(|error| problem_to_error(of_sign_in(error).into_problem()))?;
        Ok(Some(SignInUserPayload::of(&signed_in, echoed)))
    }
}

#[cfg(test)]
mod tests;
