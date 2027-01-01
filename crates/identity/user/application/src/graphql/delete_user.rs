//! The mutation `deleteUser`, its input and its payload.

pub mod input;
pub mod payload;

use std::sync::Arc;

use async_graphql::{Context, Object};
use shared_application::graphql::problem_to_error;
use shared_application::http::{ClientDetails, Problem};
use shared_domain::{BusError, CommandBus};
use user_domain::access_token::Principal;

use crate::command::delete_user::{DeleteUser, UserDeletionError};
use crate::graphql::get_user::{identifier, missing_item};
use crate::problem::of_delete;
pub use input::DeleteUserInput;
pub use payload::{DeleteUserPayload, DeleteUserPayloadData, removed};

/// The mutation field `deleteUser(input: deleteUserInput!)`: removes the account of the caller.
/// An IRI that names no user answers 404 `USER_NOT_FOUND`, the account of another user 403.
#[derive(Debug, Default)]
pub struct DeleteUserMutation;

#[Object]
impl DeleteUserMutation {
    /// Deletes a User.
    #[graphql(name = "deleteUser")]
    async fn delete_user(
        &self,
        ctx: &Context<'_>,
        input: DeleteUserInput,
    ) -> async_graphql::Result<Option<DeleteUserPayload>> {
        let iri = input.id.as_str();
        let Some(id) = identifier(iri) else {
            return Err(problem_to_error(missing_item(iri)));
        };
        let commands = ctx.data::<Arc<dyn CommandBus>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let command = DeleteUser {
            id: id.to_owned(),
            caller: ctx.data_opt::<Principal>().cloned(),
            two_factor_code: input.two_factor_code,
            client_address: client.ip_address,
        };
        commands
            .dispatch(command)
            .await
            .map_err(|error| problem_to_error(problem_of(error, iri)))?;
        Ok(Some(removed(iri, input.client_mutation_id)))
    }
}

/// The problem of a failed deletion; a missing user is worded with the IRI the client sent.
fn problem_of(error: BusError<UserDeletionError>, iri: &str) -> Problem {
    match error {
        // API Platform words the item with the quoted IRI, and the message catalogue keeps it.
        BusError::Handler(UserDeletionError::NotFound) => missing_item(iri),
        other @ (BusError::NotRegistered { .. } | BusError::Handler(_)) => of_delete(other),
    }
}

#[cfg(test)]
mod tests;
