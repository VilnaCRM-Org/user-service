//! The mutations `setupTwoFactorUser`, `confirmTwoFactorUser`, `disableTwoFactorUser` and
//! `regenerateRecoveryCodesUser` with their inputs and payloads.

pub mod input;
pub mod payload;

use async_graphql::{Context, Object};
use shared_application::graphql::problem_to_error;
use shared_application::http::{ClientDetails, Problem};
use user_domain::access_token::Principal;
use validator::Validate as _;

use crate::command::two_factor::TwoFactorError;
use crate::http::confirm_two_factor::body::ConfirmTwoFactorBody;
use crate::http::disable_two_factor::body::DisableTwoFactorBody;
use crate::http::two_factor::TwoFactorState;
use crate::problem::access_denied;
use crate::problem::two_factor::of_two_factor;
pub use input::{
    ConfirmTwoFactorUserInput, DisableTwoFactorUserInput, RegenerateRecoveryCodesUserInput,
    SetupTwoFactorUserInput,
};
pub use payload::{
    AuthFields, ConfirmTwoFactorUserPayload, ConfirmTwoFactorUserPayloadData,
    DisableTwoFactorUserPayload, DisableTwoFactorUserPayloadData,
    RegenerateRecoveryCodesUserPayload, RegenerateRecoveryCodesUserPayloadData,
    SetupTwoFactorUserPayload, SetupTwoFactorUserPayloadData,
};

/// The mutation fields of the `TwoFactor` area.
#[derive(Debug, Default)]
pub struct TwoFactorMutation;

fn state<'a>(ctx: &Context<'a>) -> async_graphql::Result<(&'a TwoFactorState, &'a Principal)> {
    let principal = ctx
        .data_opt::<Principal>()
        .ok_or_else(|| problem_to_error(access_denied()))?;
    Ok((ctx.data::<TwoFactorState>()?, principal))
}

/// The address of the client of the request; empty when it is unknown.
fn client_address(ctx: &Context<'_>) -> String {
    ctx.data_opt::<ClientDetails>()
        .map_or_default(|client| client.ip_address.clone())
}

fn invalid(errors: validator::ValidationErrors) -> async_graphql::Error {
    problem_to_error(Problem::from(errors))
}

fn failed(error: &TwoFactorError) -> async_graphql::Error {
    problem_to_error(of_two_factor(error).into_problem())
}

#[Object]
impl TwoFactorMutation {
    /// SetupTwoFactors a AuthPayload. Requires a confirmed account.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot, verbatim"
    )]
    #[graphql(name = "setupTwoFactorUser")]
    async fn setup_two_factor_user(
        &self,
        ctx: &Context<'_>,
        input: SetupTwoFactorUserInput,
    ) -> async_graphql::Result<Option<SetupTwoFactorUserPayload>> {
        let (state, principal) = state(ctx)?;
        let setup = state
            .setup
            .setup(principal, &client_address(ctx))
            .await
            .map_err(|error| failed(&error))?;
        Ok(Some(SetupTwoFactorUserPayload::of(
            AuthFields::of_setup(setup),
            input.client_mutation_id,
        )))
    }

    /// ConfirmTwoFactors a AuthPayload.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot, verbatim"
    )]
    #[graphql(name = "confirmTwoFactorUser")]
    async fn confirm_two_factor_user(
        &self,
        ctx: &Context<'_>,
        input: ConfirmTwoFactorUserInput,
    ) -> async_graphql::Result<Option<ConfirmTwoFactorUserPayload>> {
        let (state, principal) = state(ctx)?;
        let body = ConfirmTwoFactorBody {
            two_factor_code: input.two_factor_code,
        };
        body.validate().map_err(invalid)?;
        let codes = state
            .confirm
            .confirm(principal, &body.two_factor_code, &client_address(ctx))
            .await
            .map_err(|error| failed(&error))?;
        Ok(Some(ConfirmTwoFactorUserPayload::of(
            AuthFields::of_confirmation(codes),
            input.client_mutation_id,
        )))
    }

    /// DisableTwoFactors a AuthPayload.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot, verbatim"
    )]
    #[graphql(name = "disableTwoFactorUser")]
    async fn disable_two_factor_user(
        &self,
        ctx: &Context<'_>,
        input: DisableTwoFactorUserInput,
    ) -> async_graphql::Result<Option<DisableTwoFactorUserPayload>> {
        let (state, principal) = state(ctx)?;
        let body = DisableTwoFactorBody {
            two_factor_code: input.two_factor_code,
        };
        body.validate().map_err(invalid)?;
        state
            .disable
            .disable(principal, &body.two_factor_code, &client_address(ctx))
            .await
            .map_err(|error| failed(&error))?;
        Ok(Some(DisableTwoFactorUserPayload::of(
            AuthFields::success(),
            input.client_mutation_id,
        )))
    }

    /// RegenerateRecoveryCodess a AuthPayload.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot, verbatim"
    )]
    #[graphql(name = "regenerateRecoveryCodesUser")]
    async fn regenerate_recovery_codes_user(
        &self,
        ctx: &Context<'_>,
        input: RegenerateRecoveryCodesUserInput,
    ) -> async_graphql::Result<Option<RegenerateRecoveryCodesUserPayload>> {
        let (state, principal) = state(ctx)?;
        let codes = state
            .regenerate
            .regenerate(principal, &client_address(ctx))
            .await
            .map_err(|error| failed(&error))?;
        Ok(Some(RegenerateRecoveryCodesUserPayload::of(
            AuthFields::of_regeneration(codes),
            input.client_mutation_id,
        )))
    }
}

#[cfg(test)]
mod tests;
