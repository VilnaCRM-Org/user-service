//! The mutation `completeTwoFactorUser`, its input and its payload.

pub mod input;
pub mod payload;

use std::sync::Arc;

use async_graphql::{Context, Object};
use shared_application::graphql::problem_to_error;
use shared_application::http::{ClientDetails, Problem};
use validator::Validate as _;

use crate::command::complete_two_factor::{CompleteTwoFactorHandler, CompleteTwoFactorRequest};
use crate::problem::complete_two_factor::of_complete;
pub use input::CompleteTwoFactorUserInput;
pub use payload::{CompleteTwoFactorUserPayload, CompleteTwoFactorUserPayloadData};

/// The mutation field `completeTwoFactorUser(input: completeTwoFactorUserInput!)`.
#[derive(Debug, Default)]
pub struct CompleteTwoFactorMutation;

#[Object]
impl CompleteTwoFactorMutation {
    /// CompleteTwoFactors a AuthPayload.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot, verbatim"
    )]
    #[graphql(name = "completeTwoFactorUser")]
    async fn complete_two_factor_user(
        &self,
        ctx: &Context<'_>,
        input: CompleteTwoFactorUserInput,
    ) -> async_graphql::Result<Option<CompleteTwoFactorUserPayload>> {
        let handler = ctx.data::<Arc<CompleteTwoFactorHandler>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let echoed = input.client_mutation_id.clone();
        let body = input.into_body();
        body.validate()
            .map_err(|errors| problem_to_error(Problem::from(errors)))?;
        let request = CompleteTwoFactorRequest::of_body(body, client);
        let completed = handler
            .complete(&request)
            .await
            .map_err(|error| problem_to_error(of_complete(&error).into_problem()))?;
        Ok(Some(CompleteTwoFactorUserPayload::of(&completed, echoed)))
    }
}

#[cfg(test)]
mod tests;
