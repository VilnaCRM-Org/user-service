use async_graphql::{EmptyMutation, EmptySubscription, Request, Schema};
use serde_json::json;
use test_support::users::{InMemoryUsers, record};

use crate::graphql::UsersQuery;
use crate::testing::{run, schema, signed_in};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn users() -> InMemoryUsers {
    InMemoryUsers::new().with(record(OWNER, "owner@example.com"))
}

#[tokio::test]
async fn the_caller_reads_the_own_account() {
    let response = run(
        &schema(users()),
        "{ meUser { id email initials confirmed twoFactorEnabled } }",
        Some(signed_in(OWNER)),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        serde_json::to_value(&response.data).unwrap(),
        json!({ "meUser": {
            "id": format!("/api/users/{OWNER}"),
            "email": "owner@example.com",
            "initials": "AB",
            "confirmed": true,
            "twoFactorEnabled": false
        }})
    );
}

#[tokio::test]
async fn the_account_of_a_token_that_outlived_it_is_null() {
    let response = run(
        &schema(users()),
        "{ meUser { id } }",
        Some(signed_in("8be90127-9840-4235-a6da-39b8debfb999")),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        serde_json::to_value(&response.data).unwrap(),
        json!({ "meUser": null })
    );
}

#[tokio::test]
async fn an_anonymous_caller_is_denied() {
    let response = run(&schema(users()), "{ meUser { id } }", None).await;

    assert_eq!(response.errors.first().unwrap().message, "Access Denied.");
}

#[tokio::test]
async fn an_unavailable_store_is_an_error() {
    let response = run(
        &schema(InMemoryUsers::failing()),
        "{ meUser { id } }",
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(response.errors.len(), 1);
}

#[tokio::test]
async fn a_schema_without_the_query_bus_reports_it() {
    let schema = Schema::build(UsersQuery::default(), EmptyMutation, EmptySubscription).finish();

    let response = schema.execute(Request::new("{ meUser { id } }")).await;

    assert_eq!(response.errors.len(), 1);
}
