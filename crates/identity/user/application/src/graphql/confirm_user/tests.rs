use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Schema, Variables};
use serde_json::json;
use shared_domain::{CommandBus, QueryBus};
use test_support::bus::{FakeCommandBus, FakeQueryBus};
use test_support::users::record;
use user_domain::user::UserRepositoryError;

use crate::command::confirm_user::{
    ConfirmUser, ConfirmUserError, ConfirmationFound, ConfirmationTarget,
};
use crate::graphql::{UsersMutation, UsersQuery};
use crate::query::get_user::UserView;

const MUTATION: &str = "mutation($input: confirmUserInput!) { \
    confirmUser(input: $input) { clientMutationId user { id email confirmed } } }";

fn view() -> UserView {
    UserView {
        id: "8be90127-9840-4235-a6da-39b8debfb223".to_owned(),
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        confirmed: false,
        has_password: true,
        pending_email: None,
        two_factor_enabled: None,
        avatar_url: None,
    }
}

fn found() -> ConfirmationFound {
    ConfirmationFound {
        view: view(),
        token_hash: "digest-abc".to_owned(),
        user: record("8be90127-9840-4235-a6da-39b8debfb223", "a@example.com"),
    }
}

async fn run(
    target: Result<ConfirmationFound, ConfirmUserError>,
    input: serde_json::Value,
) -> async_graphql::Response {
    let queries: Arc<dyn QueryBus> = Arc::new(FakeQueryBus::answering(
        move |_query: ConfirmationTarget| target.clone(),
    ));
    let commands: Arc<dyn CommandBus> =
        Arc::new(FakeCommandBus::handling(|_command: ConfirmUser| Ok(())));
    let schema = Schema::build(
        UsersQuery::default(),
        UsersMutation::default(),
        EmptySubscription,
    )
    .data(queries)
    .data(commands)
    .finish();
    schema
        .execute(Request::new(MUTATION).variables(Variables::from_json(json!({ "input": input }))))
        .await
}

fn code(response: &async_graphql::Response) -> String {
    let error = response.errors.first().unwrap();
    let code = error.extensions.as_ref().unwrap().get("code").unwrap();
    code.clone()
        .into_json()
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn a_valid_token_returns_the_confirmed_user_and_echoes_the_mutation_id() {
    let response = run(
        Ok(found()),
        json!({"clientMutationId": "m1", "token": "abc"}),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert_eq!(data["confirmUser"]["clientMutationId"], "m1");
    assert_eq!(data["confirmUser"]["user"]["confirmed"], true);
    assert_eq!(
        data["confirmUser"]["user"]["id"],
        "/api/users/8be90127-9840-4235-a6da-39b8debfb223"
    );
}

#[tokio::test]
async fn an_unknown_token_is_the_token_not_found_error() {
    let response = run(
        Err(ConfirmUserError::TokenNotFound),
        json!({"token": "abc"}),
    )
    .await;

    assert_eq!(code(&response), "CONFIRMATION_TOKEN_NOT_FOUND");
    let status = response.errors[0]
        .extensions
        .as_ref()
        .unwrap()
        .get("status")
        .unwrap()
        .clone()
        .into_json()
        .unwrap();
    assert_eq!(status, 404);
}

#[tokio::test]
async fn a_blank_token_is_a_validation_error() {
    let response = run(Ok(found()), json!({"token": ""})).await;
    assert_eq!(code(&response), "VALIDATION_FAILED");
}

#[tokio::test]
async fn a_failing_store_is_an_internal_error() {
    let response = run(
        Err(ConfirmUserError::Store(UserRepositoryError::Unavailable)),
        json!({"token": "abc"}),
    )
    .await;
    assert_eq!(code(&response), "INTERNAL_SERVER_ERROR");
}

#[test]
fn the_debug_form_of_the_input_hides_the_token() {
    let input = super::ConfirmUserInput {
        client_mutation_id: Some("m".to_owned()),
        token: "secret-token".to_owned(),
    };

    let text = format!("{input:?}");

    assert!(text.contains("\"m\""));
    assert!(!text.contains("secret"));
}
