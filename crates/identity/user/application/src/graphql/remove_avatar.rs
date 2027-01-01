//! The mutation `removeAvatarUser`, its input and its payload.

pub mod input;
pub mod payload;

use std::sync::Arc;

use async_graphql::{Context, Object};
use shared_application::graphql::problem_to_error;
use shared_application::http::{ClientDetails, Problem};
use shared_domain::{BusError, CommandBus, QueryBus};
use user_domain::access_token::Principal;

use crate::command::remove_avatar::{RemoveAvatar, RemoveAvatarError};
use crate::graphql::get_user::user::User;
use crate::graphql::get_user::{identifier, missing_item};
use crate::problem::avatar::of_remove;
use crate::problem::of_read;
use crate::query::get_user::GetUser;
pub use input::RemoveAvatarUserInput;
pub use payload::RemoveAvatarUserPayload;

/// The mutation field `removeAvatarUser(input: removeAvatarUserInput!)`: removes the picture of
/// the caller. An IRI that names no user answers 404 `USER_NOT_FOUND`, the record of another user
/// 403.
#[derive(Debug, Default)]
pub struct RemoveAvatarMutation;

#[Object]
impl RemoveAvatarMutation {
    #[expect(
        clippy::doc_markdown,
        reason = "the doc comment is the schema description of the contract, in the wording of API Platform"
    )]
    /// RemoveAvatars a User.
    #[graphql(name = "removeAvatarUser")]
    async fn remove_avatar_user(
        &self,
        ctx: &Context<'_>,
        input: RemoveAvatarUserInput,
    ) -> async_graphql::Result<Option<RemoveAvatarUserPayload>> {
        let iri = input.id.as_str();
        let Some(id) = identifier(iri) else {
            return Err(problem_to_error(missing_item(iri)));
        };
        let caller = ctx.data_opt::<Principal>().cloned();
        let commands = ctx.data::<Arc<dyn CommandBus>>()?;
        let queries = ctx.data::<Arc<dyn QueryBus>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        commands
            .dispatch(RemoveAvatar {
                id: id.to_owned(),
                caller: caller.clone(),
                client_address: client.ip_address,
            })
            .await
            .map_err(|error| problem_to_error(problem_of(error, iri)))?;
        let view = queries
            .ask(GetUser {
                id: id.to_owned(),
                caller,
            })
            .await
            .map_err(|error| problem_to_error(of_read(error)))?;
        Ok(Some(RemoveAvatarUserPayload {
            user: Some(User::from(&view)),
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

/// The problem of a failed removal; a missing user is worded with the IRI the client sent.
fn problem_of(error: BusError<RemoveAvatarError>, iri: &str) -> Problem {
    match error {
        // API Platform words the item with the quoted IRI, and the message catalogue keeps it.
        BusError::Handler(RemoveAvatarError::NotFound) => missing_item(iri),
        other @ (BusError::NotRegistered { .. } | BusError::Handler(_)) => of_remove(other),
    }
}

#[cfg(test)]
mod tests;
