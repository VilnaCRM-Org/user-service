use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Schema, Variables};
use serde_json::json;
use shared_domain::{CommandBus, Locale, QueryBus};
use user_domain::access_token::Principal;

use crate::command::update_user::UpdateUserError;
use crate::error::UserReadError;
use crate::graphql::{UsersMutation, UsersQuery};
use crate::http::update_user::doubles::{Buses, OWNER};
use crate::testing::signed_in;

use super::UpdateUserMutation;

const MUTATION: &str = "mutation($input: updateUserInput!) { \
    updateUser(input: $input) { clientMutationId user { id email initials } } }";

#[derive(async_graphql::MergedObject, Default)]
struct Mutation(UsersMutation, UpdateUserMutation);

async fn run(
    buses: &Arc<Buses>,
    input: serde_json::Value,
    caller: Option<Principal>,
) -> async_graphql::Response {
    run_in(buses, input, caller, Locale::En).await
}

async fn run_in(
    buses: &Arc<Buses>,
    input: serde_json::Value,
    caller: Option<Principal>,
    locale: Locale,
) -> async_graphql::Response {
    let queries: Arc<dyn QueryBus> = Arc::<Buses>::clone(buses);
    let commands: Arc<dyn CommandBus> = Arc::<Buses>::clone(buses);
    let schema = Schema::build(
        UsersQuery::default(),
        Mutation::default(),
        EmptySubscription,
    )
    .data(queries)
    .data(commands)
    .finish();
    let mut request =
        Request::new(MUTATION).variables(Variables::from_json(json!({ "input": input })));
    if let Some(principal) = caller {
        request = request.data(principal);
    }
    request = request.data(shared_application::http::ClientDetails {
        ip_address: "203.0.113.7".to_owned(),
        user_agent: String::new(),
    });
    schema.execute(request.data(locale)).await
}

fn iri() -> String {
    format!("/api/users/{OWNER}")
}

fn message(response: &async_graphql::Response) -> String {
    response.errors[0].message.clone()
}

#[tokio::test]
async fn the_owner_updates_the_profile_and_gets_the_user_back() {
    let buses = Arc::new(Buses::new());

    let response = run(
        &buses,
        json!({"clientMutationId": "m1", "id": iri(), "initials": "New Name", "password": "Password1!", "newPassword": "Passw0rd1"}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert_eq!(data["updateUser"]["clientMutationId"], "m1");
    assert_eq!(data["updateUser"]["user"]["id"], iri());
    let sent = buses.dispatched();
    assert_eq!(sent[0].old_password.as_deref(), Some("Password1!"));
    assert_eq!(sent[0].new_password.as_deref(), Some("Passw0rd1"));
    assert_eq!(sent[0].email, "owner@example.com");
}

#[tokio::test]
async fn an_address_is_passed_on_as_sent() {
    let buses = Arc::new(Buses::new());

    let response = run(
        &buses,
        json!({"id": iri(), "email": "New@Example.COM"}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(buses.dispatched()[0].email, "New@Example.COM");
}

#[tokio::test]
async fn an_anonymous_caller_is_refused() {
    let buses = Arc::new(Buses::new());

    let response = run(&buses, json!({"id": iri()}), None).await;

    assert_eq!(message(&response), "Access Denied.");
    assert_eq!(buses.dispatched().len(), 0);
}

#[tokio::test]
async fn an_identifier_that_is_no_iri_is_not_found() {
    let buses = Arc::new(Buses::new());

    let response = run(&buses, json!({"id": "nope"}), Some(signed_in(OWNER))).await;

    assert_eq!(message(&response), "error.not.found.graphql");
}

#[tokio::test]
async fn a_missing_user_is_not_found() {
    let mut buses = Buses::new();
    buses.read = Err(UserReadError::NotFound);

    let response = run(
        &Arc::new(buses),
        json!({"id": iri()}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(response.errors.len(), 1);
    assert_eq!(message(&response), "error.not.found.graphql");
}

#[tokio::test]
async fn a_read_that_is_forbidden_keeps_its_problem() {
    let mut buses = Buses::new();
    buses.read = Err(UserReadError::Forbidden);

    let response = run(
        &Arc::new(buses),
        json!({"id": iri()}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_ne!(message(&response), "error.not.found.graphql");
}

#[tokio::test]
async fn a_broken_rule_is_reported() {
    let buses = Arc::new(Buses::new());

    let response = run(
        &buses,
        json!({"id": iri(), "newPassword": "short"}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(response.errors.len(), 1);
    assert_eq!(buses.dispatched().len(), 0);
}

#[tokio::test]
async fn a_wrong_current_password_is_reported() {
    let mut buses = Buses::new();
    buses.refusal = || Some(UpdateUserError::InvalidPassword);

    let response = run(
        &Arc::new(buses),
        json!({"id": iri(), "password": "x", "newPassword": "Passw0rd1"}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(message(&response), "error.invalid-password");
}

#[test]
fn the_debug_form_of_the_input_hides_the_passwords_and_the_code() {
    let input = super::UpdateUserInput {
        client_mutation_id: Some("m".to_owned()),
        id: async_graphql::ID::from("/api/users/1"),
        new_password: Some("secret-new".to_owned()),
        password: Some("secret-old".to_owned()),
        email: Some("a@b.c".to_owned()),
        initials: Some("Ab".to_owned()),
        two_factor_code: Some("secret-code".to_owned()),
    };

    let text = format!("{input:?}");

    assert!(text.contains("a@b.c") && text.contains("Ab"));
    assert!(!text.contains("secret"));
}

#[tokio::test]
async fn the_command_carries_the_client_and_a_locked_account_is_reported_as_423() {
    let mut buses = Buses::new();
    buses.refusal = || {
        Some(UpdateUserError::Locked {
            retry_after: std::time::Duration::from_mins(15),
        })
    };
    let buses = Arc::new(buses);

    let response = run(
        &buses,
        json!({"id": iri(), "password": "x", "newPassword": "Passw0rd1"}),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(message(&response), "Account temporarily locked");
    let extensions = response.errors[0].extensions.as_ref().unwrap();
    assert_eq!(
        extensions.get("status"),
        Some(&async_graphql::Value::from(423))
    );
    assert_eq!(buses.dispatched()[0].client_address, "203.0.113.7");
}

#[tokio::test]
async fn the_update_is_in_the_language_of_the_request() {
    for locale in Locale::ALL {
        let buses = Arc::new(Buses::new());
        let input = json!({"id": iri(), "initials": "New Name"});

        let response = run_in(&buses, input, Some(signed_in(OWNER)), locale).await;

        assert!(response.errors.is_empty(), "{:?}", response.errors);
        assert_eq!(buses.dispatched()[0].locale, locale);
    }
}
