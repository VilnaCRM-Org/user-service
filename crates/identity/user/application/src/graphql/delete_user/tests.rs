use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema};
use serde_json::{Value, json};
use shared_application::http::ClientDetails;
use shared_domain::CommandBus;
use test_support::bus::FakeCommandBus;
use user_domain::access_token::Principal;
use user_domain::deletion::AccountRemovalError;

use crate::command::delete_user::{DeleteUser, UserDeletionError};
use crate::graphql::{UsersMutation, UsersQuery};
use crate::step_up::StepUpError;
use crate::testing::signed_in;

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn schema(bus: Arc<FakeCommandBus>) -> Schema<UsersQuery, UsersMutation, EmptySubscription> {
    let commands: Arc<dyn CommandBus> = bus;
    Schema::build(
        UsersQuery::default(),
        UsersMutation::default(),
        EmptySubscription,
    )
    .data(commands)
    .finish()
}

fn mutation(id: &str) -> String {
    format!(
        r#"mutation {{ deleteUser(input: {{ id: "{id}", clientMutationId: "m" }}) {{ clientMutationId user {{ id }} }} }}"#
    )
}

async fn run(bus: Arc<FakeCommandBus>, query: &str, caller: Option<Principal>) -> Response {
    let request = Request::new(query);
    let request = match caller {
        Some(principal) => request.data(principal),
        None => request,
    };
    let client = ClientDetails {
        ip_address: "203.0.113.9".to_owned(),
        user_agent: "graphql-tests".to_owned(),
    };
    schema(bus).execute(request.data(client)).await
}

fn answering(outcome: fn() -> Result<(), UserDeletionError>) -> Arc<FakeCommandBus> {
    Arc::new(FakeCommandBus::handling(move |_command: DeleteUser| {
        outcome()
    }))
}

fn error_of(response: &Response) -> Value {
    serde_json::to_value(&response.errors[0]).unwrap()
}

#[tokio::test]
async fn the_owner_deletes_the_account_and_gets_the_payload() {
    let bus = Arc::new(FakeCommandBus::handling(|command: DeleteUser| {
        assert_eq!(command.id, OWNER);
        assert_eq!(command.caller, Some(signed_in(OWNER)));
        assert_eq!(command.client_address, "203.0.113.9");
        Ok(())
    }));

    let response = run(
        Arc::clone(&bus),
        &mutation(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        serde_json::to_value(&response.data).unwrap(),
        json!({"deleteUser": {
            "clientMutationId": "m", "user": {"id": format!("/api/users/{OWNER}")}
        }})
    );
    assert_eq!(bus.dispatched(), ["DeleteUser"]);
}

#[tokio::test]
async fn a_missing_user_is_user_not_found() {
    let iri = format!("/api/users/{OWNER}");

    let response = run(
        answering(|| Err(UserDeletionError::NotFound)),
        &mutation(&iri),
        Some(signed_in(OWNER)),
    )
    .await;

    let error = error_of(&response);
    assert_eq!(error["extensions"]["code"], "USER_NOT_FOUND");
    assert_eq!(error["extensions"]["status"], 404);
    assert_eq!(error["path"], json!(["deleteUser"]));
    // The service translates the key into `Item "<iri>" not found.` in its final touch.
    assert_eq!(error["message"], "error.not.found.graphql");
}

#[tokio::test]
async fn an_iri_that_names_no_user_is_not_found_and_dispatches_nothing() {
    let bus = answering(|| Ok(()));

    let response = run(
        Arc::clone(&bus),
        &mutation("/api/things/1"),
        Some(signed_in(OWNER)),
    )
    .await;

    let error = error_of(&response);
    assert_eq!(error["extensions"]["code"], "NOT_FOUND");
    assert_eq!(error["extensions"]["status"], 404);
    assert_eq!(bus.dispatched().len(), 0);
}

#[tokio::test]
async fn another_users_account_is_an_access_denied_error() {
    let response = run(
        answering(|| Err(UserDeletionError::Forbidden)),
        &mutation(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    let error = error_of(&response);
    assert_eq!(error["extensions"]["code"], "FORBIDDEN");
    assert_eq!(error["extensions"]["status"], 403);
    assert_eq!(error["message"], "Access Denied.");
}

#[tokio::test]
async fn a_failed_removal_is_a_500_error_without_detail() {
    let response = run(
        answering(|| Err(UserDeletionError::Removal(AccountRemovalError::Unavailable))),
        &mutation(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    let error = error_of(&response);
    assert_eq!(error["extensions"]["status"], 500);
    assert_eq!(error["message"], "Internal server error");
}

#[tokio::test]
async fn an_anonymous_caller_reaches_the_command_without_a_principal() {
    let bus = Arc::new(FakeCommandBus::handling(|command: DeleteUser| {
        assert_eq!(command.caller, None);
        Err(UserDeletionError::Forbidden)
    }));

    let response = run(bus, &mutation(&format!("/api/users/{OWNER}")), None).await;

    assert_eq!(error_of(&response)["extensions"]["status"], 403);
}

#[test]
fn the_schema_has_the_mutation_field_of_the_contract() {
    let sdl = schema(answering(|| Ok(()))).sdl();

    assert!(
        sdl.contains("deleteUser(input: deleteUserInput!): deleteUserPayload"),
        "{sdl}"
    );
}

#[tokio::test]
async fn the_two_factor_code_travels_in_the_command() {
    let bus = Arc::new(FakeCommandBus::handling(|command: DeleteUser| {
        assert_eq!(command.two_factor_code.as_deref(), Some("123456"));
        Ok(())
    }));
    let query = format!(
        r#"mutation {{ deleteUser(input: {{ id: "/api/users/{OWNER}", twoFactorCode: "123456" }}) {{ user {{ id }} }} }}"#
    );

    let response = run(Arc::clone(&bus), &query, Some(signed_in(OWNER))).await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(bus.dispatched(), ["DeleteUser"]);
}

#[tokio::test]
async fn a_refused_step_up_is_a_403_error_for_a_stale_sign_in_and_a_401_for_a_wrong_code() {
    let stale = run(
        answering(|| {
            Err(UserDeletionError::StepUp(
                StepUpError::ReauthenticationRequired,
            ))
        }),
        &mutation(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;
    let wrong = run(
        answering(|| Err(UserDeletionError::StepUp(StepUpError::CodeInvalid))),
        &mutation(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(error_of(&stale)["extensions"]["status"], 403);
    assert_eq!(error_of(&stale)["message"], "Re-authentication required.");
    assert_eq!(error_of(&wrong)["extensions"]["status"], 401);
}
