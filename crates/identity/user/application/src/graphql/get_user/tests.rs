use std::sync::Arc;

use async_graphql::{EmptyMutation, EmptySubscription, Request, Schema, Value};
use rstest::rstest;
use serde_json::{Value as Json, json};
use shared_domain::QueryBus;
use test_support::bus::FakeQueryBus;
use test_support::users::{InMemoryUsers, record};

use super::{identifier, missing_item};
use crate::graphql::UsersQuery;
use crate::testing::{run, schema, signed_in};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";

fn users() -> InMemoryUsers {
    let mut owner = record(OWNER, "owner@example.com");
    owner.two_factor_enabled = true;
    owner.pending_email = Some("new@example.com".to_owned());
    InMemoryUsers::new()
        .with(owner)
        .with(record(OTHER, "other@example.com"))
}

fn query(id: &str) -> String {
    format!(
        r#"{{ user(id: "{id}") {{ id email initials confirmed twoFactorEnabled hasPassword pendingEmail avatarUrl }} }}"#
    )
}

fn data_of(response: &async_graphql::Response) -> Json {
    serde_json::to_value(&response.data).unwrap()
}

#[rstest]
#[case("/api/users/abc", Some("abc"))]
#[case("/api/users/", None)]
#[case("/api/users", None)]
#[case("/api/usersabc", None)]
#[case("abc", None)]
#[case("/api/other/abc", None)]
fn only_the_iri_of_a_user_names_an_identifier(#[case] iri: &str, #[case] expected: Option<&str>) {
    assert_eq!(identifier(iri), expected);
}

#[tokio::test]
async fn the_owner_reads_every_field_of_the_own_record() {
    let response = run(
        &schema(users()),
        &query(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        data_of(&response),
        json!({ "user": {
            "id": format!("/api/users/{OWNER}"),
            "email": "owner@example.com",
            "initials": "AB",
            "confirmed": true,
            "twoFactorEnabled": true,
            "hasPassword": true,
            "pendingEmail": "new@example.com",
            "avatarUrl": null
        }})
    );
}

#[rstest]
#[case::missing("/api/users/8be90127-9840-4235-a6da-39b8debfb999")]
#[case::too_long("/api/users/8be90127-9840-4235-a6da-39b8debfb221a")]
#[case::not_a_uuid("/api/users/aaaaaa")]
#[case::not_an_iri("aaaaaa")]
#[tokio::test]
async fn a_user_that_does_not_exist_is_null_without_an_error(#[case] id: &str) {
    let response = run(&schema(users()), &query(id), Some(signed_in(OWNER))).await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(data_of(&response), json!({ "user": null }));
}

#[tokio::test]
async fn another_users_record_is_an_access_denied_error() {
    let response = run(
        &schema(users()),
        &query(&format!("/api/users/{OTHER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    let error = response.errors.first().unwrap();
    assert_eq!(error.message, "Access Denied.");
    let extensions = serde_json::to_value(&error.extensions).unwrap();
    assert_eq!(extensions["code"], "FORBIDDEN");
    assert_eq!(extensions["status"], 403);
    assert_eq!(response.data, Value::Null);
}

#[tokio::test]
async fn an_anonymous_caller_is_denied() {
    let response = run(
        &schema(users()),
        &query(&format!("/api/users/{OWNER}")),
        None,
    )
    .await;

    assert_eq!(response.errors.first().unwrap().message, "Access Denied.");
}

#[tokio::test]
async fn an_unavailable_store_is_the_internal_error() {
    let response = run(
        &schema(InMemoryUsers::failing()),
        &query(&format!("/api/users/{OWNER}")),
        Some(signed_in(OWNER)),
    )
    .await;

    let error = response.errors.first().unwrap();
    let extensions = serde_json::to_value(&error.extensions).unwrap();
    assert_eq!(extensions["code"], "INTERNAL_SERVER_ERROR");
    assert_eq!(extensions["status"], 500);
}

#[tokio::test]
async fn a_schema_without_the_query_bus_reports_it() {
    let schema = Schema::build(UsersQuery::default(), EmptyMutation, EmptySubscription).finish();

    let response = schema
        .execute(Request::new(query(&format!("/api/users/{OWNER}"))))
        .await;

    assert_eq!(response.errors.len(), 1);
    assert!(
        response.errors[0].message.contains("Data"),
        "{:?}",
        response.errors
    );
}

#[tokio::test]
async fn a_bus_without_the_handler_is_the_internal_error() {
    let bus: Arc<dyn QueryBus> = Arc::new(FakeQueryBus::unregistered());
    let schema = Schema::build(UsersQuery::default(), EmptyMutation, EmptySubscription)
        .data(bus)
        .finish();

    let response = schema
        .execute(Request::new(query(&format!("/api/users/{OWNER}"))).data(signed_in(OWNER)))
        .await;

    assert_eq!(response.data, Value::Null);
    assert_eq!(response.errors.len(), 1);
}

#[test]
fn a_missing_item_names_the_iri_in_quotes() {
    let problem = missing_item("/api/users/1");

    let translation = problem.translation().unwrap();
    assert_eq!(translation.key, "error.not.found.graphql");
    assert_eq!(
        translation.args,
        vec![("id", shared_domain::Arg::from("\"/api/users/1\""))]
    );
}
