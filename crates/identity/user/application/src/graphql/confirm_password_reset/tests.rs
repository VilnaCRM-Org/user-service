use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema};
use serde_json::{Value, json};
use shared_domain::{CommandBus, Locale};
use test_support::bus::FakeCommandBus;
use user_domain::password_reset::{ConfirmationError, TokenRefusal};

use super::{ConfirmPasswordResetMutation, ConfirmPasswordResetUserInput};
use crate::command::confirm_password_reset::{ConfirmPasswordReset, ConfirmPasswordResetError};
use crate::graphql::UsersQuery;
use crate::testing::{fresh_password, language_bus};

type Outcome = fn() -> Result<(), ConfirmPasswordResetError>;

fn answering(outcome: Outcome) -> Arc<FakeCommandBus> {
    Arc::new(FakeCommandBus::handling(
        move |_command: ConfirmPasswordReset| outcome(),
    ))
}

async fn run(bus: Arc<FakeCommandBus>, query: &str) -> Response {
    execute(bus, Request::new(query)).await
}

async fn execute(bus: Arc<FakeCommandBus>, request: Request) -> Response {
    let commands: Arc<dyn CommandBus> = bus;
    Schema::build(
        UsersQuery::default(),
        ConfirmPasswordResetMutation,
        EmptySubscription,
    )
    .data(commands)
    .finish()
    .execute(request)
    .await
}

fn mutation(token: &str, password: &str) -> String {
    format!(
        r#"mutation {{ confirmPasswordResetUser(input: {{ token: "{token}", newPassword: "{password}", clientMutationId: "m" }}) {{ clientMutationId user {{ id }} }} }}"#
    )
}

fn error_of(response: &Response) -> Value {
    serde_json::to_value(&response.errors[0]).unwrap()
}

#[tokio::test]
async fn a_confirmation_answers_an_empty_payload_that_echoes_the_client_mutation_id() {
    let bus = Arc::new(FakeCommandBus::handling(|command: ConfirmPasswordReset| {
        assert_eq!(command.token, "reset-token");
        assert_eq!(command.new_password, "passWORD1");
        Ok(())
    }));

    let response = run(Arc::clone(&bus), &mutation("reset-token", "passWORD1")).await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        response.data.into_json().unwrap(),
        json!({"confirmPasswordResetUser": {"clientMutationId": "m", "user": null}})
    );
    assert_eq!(bus.dispatched(), ["ConfirmPasswordReset"]);
}

#[tokio::test]
async fn a_blank_token_or_a_weak_password_is_a_validation_error_and_dispatches_nothing() {
    for (token, password) in [("", "passWORD1"), ("t", ""), ("t", "weak")] {
        let bus = answering(|| Ok(()));

        let response = run(Arc::clone(&bus), &mutation(token, password)).await;

        assert_eq!(response.errors.len(), 1, "{token}/{password}");
        assert_eq!(bus.dispatched().len(), 0);
    }
}

#[tokio::test]
async fn an_unknown_token_is_the_php_message_with_its_code_and_status() {
    let response = run(
        answering(|| Err(ConfirmPasswordResetError::Token(TokenRefusal::NotFound))),
        &mutation("invalid-token", "newPassWORD1"),
    )
    .await;

    let error = error_of(&response);
    assert_eq!(
        error["extensions"]["code"],
        "PASSWORD_RESET_TOKEN_NOT_FOUND"
    );
    assert_eq!(error["extensions"]["status"], 404);
}

#[tokio::test]
async fn an_expired_or_used_token_is_a_400_error() {
    let outcomes: [(Outcome, &str); 2] = [
        (
            || Err(ConfirmPasswordResetError::Token(TokenRefusal::Expired)),
            "PASSWORD_RESET_TOKEN_EXPIRED",
        ),
        (
            || Err(ConfirmPasswordResetError::Token(TokenRefusal::AlreadyUsed)),
            "PASSWORD_RESET_TOKEN_ALREADY_USED",
        ),
    ];
    for (outcome, code) in outcomes {
        let response = run(answering(outcome), &mutation("t", "passWORD1")).await;

        let error = error_of(&response);
        assert_eq!(error["extensions"]["code"], code);
        assert_eq!(error["extensions"]["status"], 400);
    }
}

#[tokio::test]
async fn a_store_that_fails_is_an_internal_error() {
    let response = run(
        answering(|| {
            Err(ConfirmPasswordResetError::Store(
                ConfirmationError::Unavailable,
            ))
        }),
        &mutation("t", "passWORD1"),
    )
    .await;

    assert_eq!(response.errors.len(), 1);
    assert_ne!(
        error_of(&response)["extensions"]["code"],
        "PASSWORD_RESET_TOKEN_NOT_FOUND"
    );
}

#[test]
fn the_debug_form_of_the_input_hides_the_token_and_the_password() {
    let input = ConfirmPasswordResetUserInput {
        client_mutation_id: Some("m".to_owned()),
        token: "secret-token".to_owned(),
        new_password: "secret-password".to_owned(),
    };

    let text = format!("{input:?}");

    assert!(text.contains("\"m\""));
    assert!(!text.contains("secret"));
}

#[tokio::test]
async fn the_notice_is_asked_for_in_the_language_of_the_request() {
    for locale in Locale::ALL {
        let (bus, languages) = language_bus(|command: &ConfirmPasswordReset| command.locale);
        let request = Request::new(mutation("reset-token", &fresh_password())).data(locale);

        let response = execute(bus, request).await;

        assert!(response.errors.is_empty(), "{:?}", response.errors);
        assert_eq!(languages.taken(), [locale]);
    }
}
