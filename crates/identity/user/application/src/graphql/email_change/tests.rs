use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema, Variables};
use serde_json::{Value, json};
use shared_domain::{CommandBus, Locale, QueryBus, Uuid};
use test_support::bus::{FakeCommandBus, FakeQueryBus};
use user_domain::email_change::EmailChangeError;

use super::user_iri;
use crate::command::cancel_email_change::CancelEmailChange;
use crate::command::confirm_email_change::ConfirmEmailChange;
use crate::command::email_change::EmailChangeTokenError;
use crate::graphql::{ProfileMutation, UsersQuery};
use crate::query::email_change_owner::EmailChangeOwner;
use crate::testing::language_bus;

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn confirm(input: &str) -> String {
    format!(
        "mutation($input: confirmEmailChangeUserInput!) {{ \
         confirmEmailChangeUser(input: $input) {{ clientMutationId user {{ id }} }} }}{input}"
    )
}

fn cancel() -> &'static str {
    "mutation($input: cancelEmailChangeUserInput!) { \
     cancelEmailChangeUser(input: $input) { clientMutationId user { id } } }"
}

/// What the buses answer: the owner of the token and the outcome of the settlement.
struct Answers {
    owner: fn() -> Result<Uuid, EmailChangeTokenError>,
    settled: fn() -> Result<(), EmailChangeTokenError>,
}

fn owner() -> Result<Uuid, EmailChangeTokenError> {
    Uuid::parse(OWNER).map_err(|_malformed| EmailChangeTokenError::TokenNotFound)
}

async fn run(answers: Answers, query: &str, input: Value) -> Response {
    let Answers { owner, settled } = answers;
    execute(
        Arc::new(Dispatch::answering(settled)),
        owner,
        query,
        input,
        Locale::En,
    )
    .await
}

async fn execute(
    commands: Arc<dyn CommandBus>,
    owner: fn() -> Result<Uuid, EmailChangeTokenError>,
    query: &str,
    input: Value,
    locale: Locale,
) -> Response {
    let queries: Arc<dyn QueryBus> =
        Arc::new(FakeQueryBus::answering(move |_query: EmailChangeOwner| {
            owner()
        }));
    let schema = Schema::build(
        UsersQuery::default(),
        ProfileMutation::default(),
        EmptySubscription,
    )
    .data(queries)
    .data(commands)
    .finish();
    schema
        .execute(
            Request::new(query)
                .variables(Variables::from_json(json!({ "input": input })))
                .data(locale),
        )
        .await
}

/// A command bus that answers both commands with the same outcome.
#[derive(Debug)]
struct Dispatch {
    confirm: FakeCommandBus,
    cancel: FakeCommandBus,
}

impl Dispatch {
    fn answering(outcome: fn() -> Result<(), EmailChangeTokenError>) -> Self {
        Self {
            confirm: FakeCommandBus::handling(move |command: ConfirmEmailChange| {
                assert_eq!(command.token, "abc");
                outcome()
            }),
            cancel: FakeCommandBus::handling(move |command: CancelEmailChange| {
                assert_eq!(command.token, "abc");
                outcome()
            }),
        }
    }
}

#[async_trait::async_trait]
impl CommandBus for Dispatch {
    async fn dispatch_erased(
        &self,
        command_type: std::any::TypeId,
        name: &'static str,
        command: shared_domain::ErasedMessage,
    ) -> Result<(), shared_domain::ErasedBusError> {
        if name == "ConfirmEmailChange" {
            self.confirm
                .dispatch_erased(command_type, name, command)
                .await
        } else {
            self.cancel
                .dispatch_erased(command_type, name, command)
                .await
        }
    }
}

fn code(response: &Response) -> String {
    let error = response.errors.first().unwrap();
    let code = error.extensions.as_ref().unwrap().get("code").unwrap();
    code.clone()
        .into_json()
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn the_iri_of_a_user_is_the_collection_path_and_the_id() {
    assert_eq!(user_iri(OWNER).as_str(), format!("/api/users/{OWNER}"));
}

#[tokio::test]
async fn a_confirmation_answers_the_iri_of_the_owner_and_echoes_the_mutation_id() {
    let response = run(
        Answers {
            owner,
            settled: || Ok(()),
        },
        &confirm(""),
        json!({"clientMutationId": "m1", "token": "abc"}),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert_eq!(data["confirmEmailChangeUser"]["clientMutationId"], "m1");
    assert_eq!(
        data["confirmEmailChangeUser"]["user"]["id"],
        format!("/api/users/{OWNER}")
    );
}

#[tokio::test]
async fn a_cancellation_answers_the_iri_of_the_owner() {
    let response = run(
        Answers {
            owner,
            settled: || Ok(()),
        },
        cancel(),
        json!({"token": "abc"}),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert_eq!(
        data["cancelEmailChangeUser"]["user"]["id"],
        format!("/api/users/{OWNER}")
    );
    assert_eq!(
        data["cancelEmailChangeUser"]["clientMutationId"],
        Value::Null
    );
}

#[tokio::test]
async fn a_blank_token_is_a_validation_error_before_any_lookup() {
    let response = run(
        Answers {
            owner,
            settled: || Ok(()),
        },
        &confirm(""),
        json!({"token": ""}),
    )
    .await;

    assert_eq!(code(&response), "VALIDATION_FAILED");
}

#[tokio::test]
async fn an_unknown_token_is_the_404_with_the_php_message() {
    let response = run(
        Answers {
            owner: || Err(EmailChangeTokenError::TokenNotFound),
            settled: || Ok(()),
        },
        cancel(),
        json!({"token": "abc"}),
    )
    .await;

    assert_eq!(code(&response), "EMAIL_CHANGE_TOKEN_NOT_FOUND");
    assert_eq!(
        response.errors[0].message,
        "error.email-change-token-not-found"
    );
}

#[tokio::test]
async fn a_refusal_of_the_settlement_is_its_problem() {
    let response = run(
        Answers {
            owner,
            settled: || Err(EmailChangeTokenError::TokenExpired),
        },
        &confirm(""),
        json!({"token": "abc"}),
    )
    .await;

    assert_eq!(code(&response), "EMAIL_CHANGE_TOKEN_EXPIRED");
    assert_eq!(
        response.errors[0].message,
        "error.email-change-token-expired"
    );
}

#[tokio::test]
async fn a_failed_owner_lookup_is_the_500_problem() {
    let response = run(
        Answers {
            owner: || Err(EmailChangeTokenError::Store(EmailChangeError::Unavailable)),
            settled: || Ok(()),
        },
        &confirm(""),
        json!({"token": "abc"}),
    )
    .await;

    assert_eq!(code(&response), "INTERNAL_SERVER_ERROR");
}

#[tokio::test]
async fn a_confirmation_is_in_the_language_of_the_request() {
    for locale in Locale::ALL {
        let (bus, languages) = language_bus(|command: &ConfirmEmailChange| command.locale);

        let response = execute(bus, owner, &confirm(""), json!({"token": "abc"}), locale).await;

        assert!(response.errors.is_empty(), "{:?}", response.errors);
        assert_eq!(languages.taken(), [locale]);
    }
}
