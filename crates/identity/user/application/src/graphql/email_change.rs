//! What the two token-only e-mail change mutations share.
//!
//! Both validate the token, find its owner, settle the token and name the owner in the payload
//! (`AbstractEmailChangeTokenMutationResolver`).

use std::sync::Arc;

use async_graphql::{Context, ID};
use shared_application::graphql::problem_to_error;
use shared_domain::{Command, CommandBus, QueryBus};
use user_domain::email_change::RequestKind;

use crate::command::email_change::EmailChangeTokenError;
use crate::http::confirm_user::check;
use crate::problem::email_change::of_email_change;
use crate::query::email_change_owner::EmailChangeOwner;

/// The IRI of the user `id`.
#[must_use]
pub fn user_iri(id: &str) -> ID {
    ID::from(format!("/api/users/{id}"))
}

/// Settles `token` with `command` and answers the IRI of the account it belongs to.
///
/// # Errors
///
/// The GraphQL error of the problem: 422 for a blank token, 404 for a token that no request holds,
/// and the errors of the settlement.
pub async fn settle<C>(
    ctx: &Context<'_>,
    kind: RequestKind,
    token: &str,
    command: C,
) -> async_graphql::Result<ID>
where
    C: Command<Error = EmailChangeTokenError>,
{
    check(token).map_err(problem_to_error)?;
    let queries = ctx.data::<Arc<dyn QueryBus>>()?;
    let commands = ctx.data::<Arc<dyn CommandBus>>()?;
    let owner = queries
        .ask(EmailChangeOwner {
            kind,
            token: token.to_owned(),
        })
        .await
        .map_err(|error| problem_to_error(of_email_change(error)))?;
    commands
        .dispatch(command)
        .await
        .map_err(|error| problem_to_error(of_email_change(error)))?;
    Ok(user_iri(&owner.to_string()))
}

/// The input, the payload and the payload data of one token-only mutation, with the names and the
/// description of the contract snapshot.
macro_rules! token_mutation {
    (
        $description:literal,
        $input:ident ($input_name:literal),
        $payload:ident ($payload_name:literal),
        $data:ident ($data_name:literal)
    ) => {
        #[doc = $description]
        #[expect(
            missing_docs,
            clippy::doc_markdown,
            reason = "the fields stay without doc comments and the description is the one of the contract snapshot"
        )]
        pub struct $input {
            pub client_mutation_id: Option<String>,
            pub token: String,
        }

        $crate::graphql::input::input_object!($input, $input_name, $description, {
            client_mutation_id: Option<String> => "clientMutationId",
            token: String => "token",
        });

        impl std::fmt::Debug for $input {
            /// Leaves the token out of the log lines.
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.debug_struct(stringify!($input)).finish_non_exhaustive()
            }
        }

        /// The user the token belonged to.
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $data {
            /// The IRI of the user.
            pub id: ::async_graphql::ID,
        }

        #[doc = $description]
        #[expect(
            missing_docs,
            clippy::doc_markdown,
            clippy::missing_errors_doc,
            reason = "the resolvers stay without doc comments and the description is the one of the contract snapshot"
        )]
        #[::async_graphql::Object(name = $data_name)]
        impl $data {
            pub async fn id(&self) -> ::async_graphql::ID {
                self.id.clone()
            }
        }

        /// The payload of the mutation.
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $payload {
            /// The user the token belonged to.
            pub user: Option<$data>,
            /// The `clientMutationId` of the input.
            pub client_mutation_id: Option<String>,
        }

        #[doc = $description]
        #[expect(
            missing_docs,
            clippy::doc_markdown,
            clippy::missing_errors_doc,
            reason = "the resolvers stay without doc comments and the description is the one of the contract snapshot"
        )]
        #[::async_graphql::Object(name = $payload_name)]
        impl $payload {
            pub async fn user(&self) -> Option<$data> {
                self.user.clone()
            }

            pub async fn client_mutation_id(&self) -> Option<String> {
                self.client_mutation_id.clone()
            }
        }
    };
}

pub(crate) use token_mutation;

#[cfg(test)]
mod tests;
