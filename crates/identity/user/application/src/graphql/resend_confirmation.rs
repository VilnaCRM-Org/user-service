//! The mutation `resendEmailToUser`.

use std::sync::Arc;

use async_graphql::{Context, ID, Object, SimpleObject};
use shared_application::graphql::{problem_to_error, request_locale};
use shared_domain::{BusError, CommandBus, Locale, QueryBus};
use user_domain::access_token::Principal;

use crate::command::resend_confirmation::{ResendConfirmation, ResendConfirmationError};
use crate::graphql::get_user::{User, identifier, missing_item};
use crate::http::resend_confirmation::{atom, of_resend};
use crate::problem::of_read;
use crate::query::get_user::GetUser;

/// ResendEmailTos a User.
#[derive(Debug)]
#[expect(
    clippy::doc_markdown,
    reason = "the text is the description of the contract"
)]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct ResendEmailToUserInput {
    pub client_mutation_id: Option<String>,
    pub id: ID,
}

crate::graphql::input::input_object!(ResendEmailToUserInput, "resendEmailToUserInput", "ResendEmailTos a User.", { client_mutation_id: Option<String> => "clientMutationId", id: ID => "id" });

/// ResendEmailTos a User.
#[derive(Debug, SimpleObject)]
#[graphql(name = "resendEmailToUserPayload")]
#[expect(
    clippy::doc_markdown,
    reason = "the text is the description of the contract"
)]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct ResendEmailToUserPayload {
    pub user: Option<User>,
    pub client_mutation_id: Option<String>,
}

/// The mutation field `resendEmailToUser(input: resendEmailToUserInput!)`: sends the owner a new
/// confirmation mail.
#[derive(Debug, Default)]
pub struct ResendEmailToUserMutation;

/// The GraphQL error of a failed resend: an unknown user is the missing item of the IRI, and a
/// refusal for coming too early also carries `extensions.retryAt`.
fn error_of(error: BusError<ResendConfirmationError>, iri: &str) -> async_graphql::Error {
    match error {
        BusError::Handler(ResendConfirmationError::UserNotFound) => {
            problem_to_error(missing_item(iri))
        }
        BusError::Handler(ResendConfirmationError::TooSoon(refusal)) => {
            let mut failure = problem_to_error(of_resend(BusError::Handler(
                ResendConfirmationError::TooSoon(refusal),
            )));
            failure
                .extensions
                .get_or_insert_with(Default::default)
                .set("retryAt", atom(refusal.retry_at));
            failure
        }
        other @ (BusError::NotRegistered { .. }
        | BusError::Handler(
            ResendConfirmationError::Forbidden
            | ResendConfirmationError::MailLimit(_)
            | ResendConfirmationError::Store(_),
        )) => problem_to_error(of_resend(other)),
    }
}

#[Object]
impl ResendEmailToUserMutation {
    /// ResendEmailTos a User.
    #[expect(
        clippy::doc_markdown,
        reason = "the text is the description of the contract"
    )]
    async fn resend_email_to_user(
        &self,
        ctx: &Context<'_>,
        input: ResendEmailToUserInput,
    ) -> async_graphql::Result<Option<ResendEmailToUserPayload>> {
        let queries = ctx.data::<Arc<dyn QueryBus>>()?;
        let commands = ctx.data::<Arc<dyn CommandBus>>()?;
        let caller = ctx.data_opt::<Principal>().cloned();
        let iri = input.id.as_str();
        let Some(id) = identifier(iri) else {
            return Err(problem_to_error(missing_item(iri)));
        };
        resend_checked(commands, caller.clone(), id, iri, request_locale(ctx)).await?;
        let view = queries
            .ask(GetUser {
                id: id.to_owned(),
                caller,
            })
            .await
            .map_err(|error| problem_to_error(of_read(error)))?;
        Ok(Some(ResendEmailToUserPayload {
            user: Some(User::from(&view)),
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

async fn resend_checked(
    commands: &Arc<dyn CommandBus>,
    caller: Option<Principal>,
    id: &str,
    iri: &str,
    locale: Locale,
) -> async_graphql::Result<()> {
    commands
        .dispatch(ResendConfirmation {
            id: id.to_owned(),
            caller,
            locale,
        })
        .await
        .map_err(|error| error_of(error, iri))
}

#[cfg(test)]
mod tests;
