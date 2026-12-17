use rstest::rstest;
use serde_json::{Value, json};
use test_support::users::{InMemoryUsers, record};

use crate::testing::{run, schema, signed_in};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";

fn users() -> InMemoryUsers {
    InMemoryUsers::new()
        .with(record(OWNER, "owner@example.com"))
        .with(record(OTHER, "other@example.com"))
}

async fn users_of(arguments: &str, caller: Option<&str>) -> async_graphql::Response {
    let query = format!(
        "{{ users{arguments} {{ totalCount edges {{ cursor node {{ id }} }} pageInfo {{ startCursor endCursor hasNextPage hasPreviousPage }} }} }}"
    );
    run(&schema(users()), &query, caller.map(signed_in)).await
}

fn data(response: &async_graphql::Response) -> Value {
    serde_json::to_value(&response.data).unwrap()
}

#[tokio::test]
async fn the_connection_holds_only_the_record_of_the_caller() {
    let response = users_of("(first: 1)", Some(OWNER)).await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        data(&response),
        json!({ "users": {
            "totalCount": 1,
            "edges": [{ "cursor": "MA==", "node": { "id": format!("/api/users/{OWNER}") } }],
            "pageInfo": {
                "startCursor": "MA==",
                "endCursor": "MA==",
                "hasNextPage": false,
                "hasPreviousPage": false
            }
        }})
    );
}

#[rstest]
#[case::default("")]
#[case::last("(last: 5)")]
#[case::before("(before: \"MQ==\")")]
#[tokio::test]
async fn the_window_covers_the_only_record(#[case] arguments: &str) {
    let response = users_of(arguments, Some(OWNER)).await;

    assert_eq!(
        data(&response)["users"]["edges"].as_array().map(Vec::len),
        Some(1)
    );
}

#[tokio::test]
async fn a_cursor_after_the_record_leaves_an_empty_page() {
    let response = users_of("(first: 1, after: \"MA==\")", Some(OWNER)).await;

    let users = &data(&response)["users"];
    assert_eq!(users["totalCount"], 1);
    assert_eq!(users["edges"], json!([]));
    assert_eq!(users["pageInfo"]["hasPreviousPage"], true);
    assert_eq!(users["pageInfo"]["hasNextPage"], false);
}

#[tokio::test]
async fn the_connection_of_a_deleted_account_is_empty() {
    let response = users_of("", Some("8be90127-9840-4235-a6da-39b8debfb999")).await;

    assert_eq!(data(&response)["users"]["totalCount"], 0);
}

#[rstest]
#[case::cursor("(after: \"!\")", "The cursor is invalid.", 400)]
#[case::negative("(first: -1)", "first and last must not be negative.", 400)]
#[tokio::test]
async fn a_bad_argument_is_a_400_error(
    #[case] arguments: &str,
    #[case] message: &str,
    #[case] status: u16,
) {
    let response = users_of(arguments, Some(OWNER)).await;

    let error = response.errors.first().unwrap();
    assert_eq!(error.message, message);
    assert_eq!(
        serde_json::to_value(&error.extensions).unwrap()["status"],
        status
    );
}

#[tokio::test]
async fn an_anonymous_caller_is_denied() {
    let response = users_of("", None).await;

    assert_eq!(response.errors.first().unwrap().message, "Access Denied.");
}

#[tokio::test]
async fn an_unavailable_store_is_the_internal_error() {
    let response = run(
        &schema(InMemoryUsers::failing()),
        "{ users { totalCount } }",
        Some(signed_in(OWNER)),
    )
    .await;

    assert_eq!(response.errors.len(), 1);
}

#[tokio::test]
async fn a_schema_without_the_query_bus_reports_it() {
    use async_graphql::{EmptyMutation, EmptySubscription, Request, Schema};

    let schema = Schema::build(
        crate::graphql::UsersQuery::default(),
        EmptyMutation,
        EmptySubscription,
    )
    .finish();

    let response = schema
        .execute(Request::new("{ users { totalCount } }"))
        .await;

    assert_eq!(response.errors.len(), 1);
}
