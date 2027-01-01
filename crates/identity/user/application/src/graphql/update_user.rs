//! The mutation `updateUser`.

use std::sync::Arc;

use async_graphql::{Context, ID, Object, SimpleObject};
use shared_application::graphql::{problem_to_error, request_locale};
use shared_application::http::ClientDetails;
use shared_domain::{CommandBus, QueryBus};
use user_domain::access_token::Principal;

use crate::graphql::get_user::{User, identifier, missing_item};
use crate::http::update_user::input::{Mode, Sent};
use crate::http::update_user::{UpdateBuses, apply, read_target, validated};
use crate::problem::access_denied;

/// Updates a User.
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct UpdateUserInput {
    pub client_mutation_id: Option<String>,
    pub id: ID,
    pub new_password: Option<String>,
    pub password: Option<String>,
    pub email: Option<String>,
    pub initials: Option<String>,
    pub two_factor_code: Option<String>,
}

crate::graphql::input::input_object!(UpdateUserInput, "updateUserInput", "Updates a User.", { client_mutation_id: Option<String> => "clientMutationId", id: ID => "id", new_password: Option<String> => "newPassword", password: Option<String> => "password", email: Option<String> => "email", initials: Option<String> => "initials", two_factor_code: Option<String> => "twoFactorCode" });

impl std::fmt::Debug for UpdateUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .field("id", &self.id)
            .field("email", &self.email)
            .field("initials", &self.initials)
            .finish_non_exhaustive()
    }
}

impl UpdateUserInput {
    fn sent(&self) -> Sent {
        Sent {
            email: self.email.clone(),
            initials: self.initials.clone(),
            old_password: self.password.clone(),
            new_password: self.new_password.clone(),
            two_factor_code: self.two_factor_code.clone(),
        }
    }
}

/// Updates a User.
#[derive(Debug, SimpleObject)]
#[graphql(name = "updateUserPayload")]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct UpdateUserPayload {
    pub user: Option<User>,
    pub client_mutation_id: Option<String>,
}

/// The mutation field `updateUser(input: updateUserInput!)`: changes the profile of the caller.
#[derive(Debug, Default)]
pub struct UpdateUserMutation;

#[Object]
impl UpdateUserMutation {
    /// Updates a User.
    async fn update_user(
        &self,
        ctx: &Context<'_>,
        input: UpdateUserInput,
    ) -> async_graphql::Result<Option<UpdateUserPayload>> {
        let queries = ctx.data::<Arc<dyn QueryBus>>()?;
        let commands = ctx.data::<Arc<dyn CommandBus>>()?;
        let caller = ctx
            .data_opt::<Principal>()
            .cloned()
            .ok_or_else(|| problem_to_error(access_denied()))?;
        let iri = input.id.as_str();
        let Some(id) = identifier(iri) else {
            return Err(problem_to_error(missing_item(iri)));
        };
        let target = read_target(queries, &caller, id).await.map_err(|problem| {
            // API Platform words the missing item with the IRI, as for `deleteUser`.
            problem_to_error(if problem.status == 404 {
                missing_item(iri)
            } else {
                problem
            })
        })?;
        let buses = UpdateBuses {
            queries: Arc::clone(queries),
            commands: Arc::clone(commands),
            client: ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default(),
            locale: request_locale(ctx),
        };
        let resolved = validated(queries, &target, Mode::Mutation, input.sent(), None)
            .await
            .map_err(problem_to_error)?;
        let updated = apply(&buses, caller, &target, resolved)
            .await
            .map_err(|rejection| problem_to_error(rejection.into_problem()))?;
        Ok(Some(UpdateUserPayload {
            user: Some(User::from(&updated)),
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

#[cfg(test)]
mod tests;
