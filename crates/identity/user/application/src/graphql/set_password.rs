//! The mutation `setPasswordUser`, its input and its payload.
//!
//! The record is read first, so a missing user is a not found error and another user's record
//! "Access Denied." before the input is looked at. The input is then checked (the password policy
//! and the length of the code), handed to the command, which answers for the proofs (409 when the
//! account has a password, the step-up errors) and the payload holds the account as it is after
//! the change.

use std::sync::Arc;

use async_graphql::{Context, ID, Object, SimpleObject};
use axum::http::StatusCode;
use shared_application::graphql::problem_to_error;
use shared_application::http::{ClientDetails, Problem};
use shared_domain::{BusError, CommandBus, QueryBus};
use user_domain::access_token::Principal;
use user_domain::user::PasswordAlreadySet;

use crate::command::set_password::{SetPassword, SetPasswordError};
use crate::graphql::get_user::{User, identifier, missing_item};
use crate::http::update_user::input::{Mode, Sent, check};
use crate::http::update_user::read_target;
use crate::problem::access_denied;
use crate::problem::hasher_busy;
use crate::problem::update_user::of_step_up;

/// SetPasswords a User.
#[expect(
    missing_docs,
    clippy::doc_markdown,
    reason = "the fields stay without doc comments and the description is the one of the contract snapshot"
)]
pub struct SetPasswordUserInput {
    pub client_mutation_id: Option<String>,
    pub id: ID,
    pub new_password: String,
    pub two_factor_code: Option<String>,
}

crate::graphql::input::input_object!(SetPasswordUserInput, "setPasswordUserInput", "SetPasswords a User.", { client_mutation_id: Option<String> => "clientMutationId", id: ID => "id", new_password: String => "newPassword", two_factor_code: Option<String> => "twoFactorCode" });

impl std::fmt::Debug for SetPasswordUserInput {
    /// Leaves the password and the code out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SetPasswordUserInput")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl SetPasswordUserInput {
    fn sent(&self) -> Sent {
        Sent {
            email: None,
            initials: None,
            old_password: None,
            new_password: Some(self.new_password.clone()),
            two_factor_code: self.two_factor_code.clone(),
        }
    }
}

/// SetPasswords a User.
#[derive(Debug, SimpleObject)]
#[graphql(name = "setPasswordUserPayload")]
#[expect(
    missing_docs,
    clippy::doc_markdown,
    reason = "the fields stay without doc comments and the description is the one of the contract snapshot"
)]
pub struct SetPasswordUserPayload {
    pub user: Option<User>,
    pub client_mutation_id: Option<String>,
}

/// The problem of a refused or failed change: 409 for an account that has a password, the
/// step-up problems, access denied, not found, or the 500 problem, whose cause is logged once.
#[must_use]
pub fn of_set_password(error: BusError<SetPasswordError>) -> Problem {
    match error {
        BusError::Handler(SetPasswordError::NotFound) => Problem::not_found(),
        BusError::Handler(SetPasswordError::Forbidden) => access_denied(),
        BusError::Handler(SetPasswordError::AlreadySet(_)) => Problem::translated(
            StatusCode::CONFLICT,
            PasswordAlreadySet::TRANSLATION_TEMPLATE,
            Vec::new(),
        )
        .with_code(PasswordAlreadySet::CODE),
        BusError::Handler(SetPasswordError::StepUp(refused)) => of_step_up(&refused),
        BusError::Handler(SetPasswordError::Hashing(ref cause)) if cause.is_busy() => hasher_busy(),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(
            SetPasswordError::Hashing(_) | SetPasswordError::Users(_) | SetPasswordError::Store(_),
        )) => Problem::internal(&failure),
    }
}

/// The mutation field `setPasswordUser(input: setPasswordUserInput!)`: sets the first password of
/// an account that has none.
#[derive(Debug, Default)]
pub struct SetPasswordMutation;

#[Object]
impl SetPasswordMutation {
    /// SetPasswords a User.
    #[expect(
        clippy::doc_markdown,
        reason = "the description is the one of the contract snapshot"
    )]
    #[graphql(name = "setPasswordUser")]
    async fn set_password_user(
        &self,
        ctx: &Context<'_>,
        input: SetPasswordUserInput,
    ) -> async_graphql::Result<Option<SetPasswordUserPayload>> {
        let queries = ctx.data::<Arc<dyn QueryBus>>()?;
        let commands = ctx.data::<Arc<dyn CommandBus>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let caller = ctx
            .data_opt::<Principal>()
            .cloned()
            .ok_or_else(|| problem_to_error(access_denied()))?;
        let iri = input.id.as_str();
        let Some(id) = identifier(iri) else {
            return Err(problem_to_error(missing_item(iri)));
        };
        let target = read_target(queries, &caller, id)
            .await
            .map_err(problem_to_error)?;
        check(Mode::Mutation, &input.sent(), false)
            .map_err(|violations| problem_to_error(Problem::validation_failed(violations)))?;
        commands
            .dispatch(SetPassword {
                id: target.id.clone(),
                caller: caller.clone(),
                new_password: input.new_password.clone(),
                two_factor_code: input.two_factor_code.clone(),
                client_address: client.ip_address,
            })
            .await
            .map_err(|error| problem_to_error(of_set_password(error)))?;
        let updated = read_target(queries, &caller, &target.id)
            .await
            .map_err(problem_to_error)?;
        Ok(Some(SetPasswordUserPayload {
            user: Some(User::from(&updated)),
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

#[cfg(test)]
mod tests;
