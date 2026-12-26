//! The mutation `refreshTokenUser`, its input and its payload.

pub mod input;
pub mod payload;

use std::sync::Arc;

use async_graphql::{Context, Object};
use shared_application::graphql::problem_to_error;
use shared_application::http::{ClientDetails, Problem};
use validator::Validate as _;

use crate::command::refresh_token::RefreshTokenHandler;
use crate::problem::refresh_token::of_refresh;
pub use input::RefreshTokenUserInput;
pub use payload::{RefreshTokenUserPayload, RefreshTokenUserPayloadData};

/// The mutation field `refreshTokenUser(input: refreshTokenUserInput!)`.
#[derive(Debug, Default)]
pub struct RefreshTokenMutation;

#[Object]
impl RefreshTokenMutation {
    /// RefreshTokens a AuthPayload.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot, verbatim"
    )]
    #[graphql(name = "refreshTokenUser")]
    async fn refresh_token_user(
        &self,
        ctx: &Context<'_>,
        input: RefreshTokenUserInput,
    ) -> async_graphql::Result<Option<RefreshTokenUserPayload>> {
        let handler = ctx.data::<Arc<RefreshTokenHandler>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let echoed = input.client_mutation_id.clone();
        let (body, request) = input.into_parts(client.ip_address);
        body.validate()
            .map_err(|errors| problem_to_error(Problem::from(errors)))?;
        let tokens = handler
            .refresh(&request)
            .await
            .map_err(|error| problem_to_error(of_refresh(error).into_problem()))?;
        Ok(Some(RefreshTokenUserPayload::of(&tokens, echoed)))
    }
}

#[cfg(test)]
mod tests;
