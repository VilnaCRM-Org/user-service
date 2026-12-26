use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema};
use serde_json::{Value, json};
use shared_application::http::ClientDetails;
use shared_domain::{CommandBus, QueryBus};
use test_support::bus::{FakeCommandBus, FakeQueryBus};
use user_domain::access_token::Principal;
use user_domain::user::UserRepositoryError;

use crate::command::remove_avatar::{RemoveAvatar, RemoveAvatarError};
use crate::error::UserReadError;
use crate::graphql::{RemoveAvatarMutation, UsersQuery};
use crate::query::get_user::{GetUser, UserView};
use crate::testing::signed_in;

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn view() -> UserView {
    UserView {
        id: OWNER.to_owned(),
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        confirmed: true,
        has_password: true,
        pending_email: None,
        two_factor_enabled: Some(false),
        avatar_url: None,
    }
}

fn schema(
    commands: Arc<FakeCommandBus>,
    read: Result<UserView, UserReadError>,
) -> Schema<UsersQuery, RemoveAvatarMutation, EmptySubscription> {
    let commands: Arc<dyn CommandBus> = commands;
    let queries: Arc<dyn QueryBus> =
        Arc::new(FakeQueryBus::answering(move |_query: GetUser| read.clone()));
    Schema::build(
        UsersQuery::default(),
        RemoveAvatarMutation,
        EmptySubscription,
    )
    .data(commands)
    .data(queries)
    .finish()
}

fn mutation(id: &str) -> String {
    format!(
        r#"mutation {{ removeAvatarUser(input: {{ id: "{id}", clientMutationId: "m" }}) {{ clientMutationId user {{ id avatarUrl }} }} }}"#
    )
}

async fn run(
    commands: Arc<FakeCommandBus>,
    read: Result<UserView, UserReadError>,
    query: &str,
    caller: Option<Principal>,
) -> Response {
    let request = Request::new(query);
    let request = match caller {
        Some(principal) => request.data(principal),
        None => request,
    };
    let client = ClientDetails {
        ip_address: "203.0.113.9".to_owned(),
        user_agent: "graphql-tests".to_owned(),
    };
    schema(commands, read).execute(request.data(client)).await
}

fn answering(outcome: fn() -> Result<(), RemoveAvatarError>) -> Arc<FakeCommandBus> {
    Arc::new(FakeCommandBus::handling(move |_command: RemoveAvatar| {
        outcome()
    }))
}

fn error_of(response: &Response) -> Value {
    serde_json::to_value(&response.errors[0]).unwrap()
}

#[tokio::test]
async fn the_owner_removes_the_avatar_and_gets_the_user_without_it() {
    let bus = Arc::new(FakeCommandBus::handling(|command: RemoveAvatar| {
        assert_eq!(command.id, OWNER);
        assert_eq!(command.caller, Some(signed_in(OWNER)));
        assert_eq!(command.client_address, "203.0.113.9");
        Ok(())
    }));

    let response = run(
        Arc::clone(&bus),
        Ok(view()),
        &mutation(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        serde_json::to_value(&response.data).unwrap(),
        json!({"removeAvatarUser": {
            "clientMutationId": "m",
            "user": {"id": format!("/api/users/{OWNER}"), "avatarUrl": null}
        }})
    );
    assert_eq!(bus.dispatched(), ["RemoveAvatar"]);
}

#[tokio::test]
async fn a_missing_user_is_user_not_found() {
    let response = run(
        answering(|| Err(RemoveAvatarError::NotFound)),
        Ok(view()),
        &mutation(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    let error = error_of(&response);
    assert_eq!(error["extensions"]["code"], "USER_NOT_FOUND");
    assert_eq!(error["extensions"]["status"], 404);
    assert_eq!(error["message"], "error.not.found.graphql");
}

#[tokio::test]
async fn an_iri_that_names_no_user_is_not_found_and_dispatches_nothing() {
    let bus = answering(|| Ok(()));

    let response = run(
        Arc::clone(&bus),
        Ok(view()),
        &mutation("/api/things/1"),
        Some(signed_in(OWNER)),
    )
    .await;

    let error = error_of(&response);
    assert_eq!(error["extensions"]["code"], "NOT_FOUND");
    assert_eq!(bus.dispatched().len(), 0);
}

#[tokio::test]
async fn another_users_record_is_an_access_denied_error() {
    let response = run(
        answering(|| Err(RemoveAvatarError::Forbidden)),
        Ok(view()),
        &mutation(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    let error = error_of(&response);
    assert_eq!(error["extensions"]["code"], "FORBIDDEN");
    assert_eq!(error["message"], "Access Denied.");
}

#[tokio::test]
async fn a_failed_store_is_a_500_error_without_detail() {
    let response = run(
        answering(|| Err(RemoveAvatarError::Users(UserRepositoryError::Unavailable))),
        Ok(view()),
        &mutation(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    let error = error_of(&response);
    assert_eq!(error["extensions"]["status"], 500);
    assert_eq!(error["message"], "Internal server error");
}

#[tokio::test]
async fn a_read_that_fails_after_the_removal_is_reported() {
    let response = run(
        answering(|| Ok(())),
        Err(UserReadError::Forbidden),
        &mutation(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(error_of(&response)["extensions"]["status"], 403);
}

#[tokio::test]
async fn an_anonymous_caller_reaches_the_command_without_a_principal() {
    let bus = Arc::new(FakeCommandBus::handling(|command: RemoveAvatar| {
        assert_eq!(command.caller, None);
        Err(RemoveAvatarError::Forbidden)
    }));

    let response = run(
        bus,
        Ok(view()),
        &mutation(&format!("/api/users/{OWNER}")),
        None,
    )
    .await;

    assert_eq!(error_of(&response)["extensions"]["status"], 403);
}

#[test]
fn the_schema_has_the_mutation_field_of_the_contract() {
    let sdl = schema(answering(|| Ok(())), Ok(view())).sdl();

    assert!(
        sdl.contains("removeAvatarUser(input: removeAvatarUserInput!): removeAvatarUserPayload"),
        "{sdl}"
    );
    assert!(sdl.contains("RemoveAvatars a User."), "{sdl}");
}
