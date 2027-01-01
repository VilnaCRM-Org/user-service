use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema};
use serde_json::{Value, json};
use shared_domain::{CommandBus, Locale};
use test_support::bus::FakeCommandBus;
use user_domain::password_reset::PasswordResetStoreError;

use super::RequestPasswordResetMutation;
use crate::command::request_password_reset::{RequestPasswordReset, RequestPasswordResetError};
use crate::graphql::UsersQuery;
use crate::testing::language_bus;

type Outcome = fn() -> Result<(), RequestPasswordResetError>;

fn answering(outcome: Outcome) -> Arc<FakeCommandBus> {
    Arc::new(FakeCommandBus::handling(
        move |_command: RequestPasswordReset| outcome(),
    ))
}

async fn run(bus: Arc<FakeCommandBus>, query: &str) -> Response {
    execute(bus, Request::new(query)).await
}

async fn execute(bus: Arc<FakeCommandBus>, request: Request) -> Response {
    let commands: Arc<dyn CommandBus> = bus;
    Schema::build(
        UsersQuery::default(),
        RequestPasswordResetMutation,
        EmptySubscription,
    )
    .data(commands)
    .finish()
    .execute(request)
    .await
}

fn mutation(email: &str) -> String {
    format!(
        r#"mutation {{ requestPasswordResetUser(input: {{ email: "{email}", clientMutationId: "m" }}) {{ clientMutationId user {{ id }} }} }}"#
    )
}

fn error_of(response: &Response) -> Value {
    serde_json::to_value(&response.errors[0]).unwrap()
}

#[tokio::test]
async fn a_request_answers_an_empty_payload_that_echoes_the_client_mutation_id() {
    let bus = Arc::new(FakeCommandBus::handling(|command: RequestPasswordReset| {
        assert_eq!(command.email, "reset@example.com");
        Ok(())
    }));

    let response = run(Arc::clone(&bus), &mutation("Reset@Example.com")).await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        response.data.into_json().unwrap(),
        json!({"requestPasswordResetUser": {"clientMutationId": "m", "user": null}})
    );
    assert_eq!(bus.dispatched(), ["RequestPasswordReset"]);
}

#[tokio::test]
async fn an_invalid_address_is_a_validation_error_and_dispatches_nothing() {
    let bus = answering(|| Ok(()));

    let response = run(Arc::clone(&bus), &mutation("nope")).await;

    assert_eq!(response.errors.len(), 1);
    assert_eq!(bus.dispatched().len(), 0);
}

#[tokio::test]
async fn a_blank_address_is_a_validation_error() {
    let response = run(answering(|| Ok(())), &mutation("")).await;

    assert_eq!(response.errors.len(), 1);
}

#[tokio::test]
async fn an_address_over_its_limit_is_the_rate_limit_error_with_its_code() {
    let response = run(
        answering(|| Err(RequestPasswordResetError::RateLimited)),
        &mutation("a@b.co"),
    )
    .await;

    let error = error_of(&response);
    assert_eq!(error["extensions"]["code"], "PASSWORD_RESET_RATE_LIMITED");
    assert_eq!(error["extensions"]["status"], 429);
}

#[tokio::test]
async fn a_store_that_fails_is_an_internal_error() {
    let response = run(
        answering(|| Err(RequestPasswordResetError::Store(PasswordResetStoreError))),
        &mutation("a@b.co"),
    )
    .await;

    assert_eq!(response.errors.len(), 1);
    assert_ne!(
        error_of(&response)["extensions"]["code"],
        "PASSWORD_RESET_RATE_LIMITED"
    );
}

#[tokio::test]
async fn the_mail_is_asked_for_in_the_language_of_the_request() {
    for locale in Locale::ALL {
        let (bus, languages) = language_bus(|command: &RequestPasswordReset| command.locale);

        let response = execute(bus, Request::new(mutation("a@b.co")).data(locale)).await;

        assert!(response.errors.is_empty(), "{:?}", response.errors);
        assert_eq!(languages.taken(), [locale]);
    }
}
