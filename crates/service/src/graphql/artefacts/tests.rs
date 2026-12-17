use async_graphql::{Request, Value};
use serde_json::{Value as Json, json};

use crate::graphql::schema::builder;

async fn run(query: &str) -> Json {
    let response = builder().finish().execute(Request::new(query)).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    serde_json::to_value(response.data).unwrap()
}

async fn error_of(query: &str) -> Json {
    let response = builder().finish().execute(Request::new(query)).await;
    serde_json::to_value(response.errors.first().unwrap()).unwrap()
}

#[tokio::test]
async fn a_lookup_answers_null() {
    let data = run(r#"{
        node(id: "/api/users/1") { id }
        emptyResponse(id: "/api/empty_responses/1") { id }
        healthCheck(id: "/api/health_checks/1") { id }
        authPayload(id: "/api/auth_payloads/1") { id }
    }"#)
    .await;

    assert_eq!(
        data,
        json!({"node": null, "emptyResponse": null, "healthCheck": null, "authPayload": null})
    );
}

#[tokio::test]
async fn a_collection_is_an_empty_connection() {
    let data = run("{
        emptyResponses { totalCount edges { cursor } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } }
        healthChecks(first: 5) { totalCount }
        authPayloads(last: 5) { totalCount }
    }")
    .await;

    assert_eq!(
        data["emptyResponses"],
        json!({
            "totalCount": 0,
            "edges": [],
            "pageInfo": {
                "hasNextPage": false,
                "hasPreviousPage": false,
                "startCursor": null,
                "endCursor": null,
            },
        })
    );
    assert_eq!(data["healthChecks"], json!({"totalCount": 0}));
    assert_eq!(data["authPayloads"], json!({"totalCount": 0}));
}

#[tokio::test]
async fn a_bad_cursor_is_a_400_graphql_error() {
    let error = error_of(r#"{ emptyResponses(after: "!") { totalCount } }"#).await;

    assert_eq!(error["message"], "The cursor is invalid.");
    assert_eq!(error["extensions"]["code"], "BAD_REQUEST");
    assert_eq!(error["extensions"]["status"], 400);
}

#[tokio::test]
async fn every_mutation_echoes_the_client_mutation_id() {
    let data = run(r#"mutation {
        createEmptyResponse(input: {clientMutationId: "a"}) { clientMutationId emptyResponse { id } }
        updateEmptyResponse(input: {id: "/api/empty_responses/1", clientMutationId: "b"}) { clientMutationId }
        deleteEmptyResponse(input: {id: "/api/empty_responses/1"}) { clientMutationId }
        createHealthCheck(input: {clientMutationId: "c"}) { clientMutationId healthCheck { id } }
        updateHealthCheck(input: {id: "/api/health_checks/1", clientMutationId: "d"}) { clientMutationId }
        deleteHealthCheck(input: {id: "/api/health_checks/1", clientMutationId: "e"}) { clientMutationId }
    }"#)
    .await;

    assert_eq!(
        data,
        json!({
            "createEmptyResponse": {"clientMutationId": "a", "emptyResponse": null},
            "updateEmptyResponse": {"clientMutationId": "b"},
            "deleteEmptyResponse": {"clientMutationId": null},
            "createHealthCheck": {"clientMutationId": "c", "healthCheck": null},
            "updateHealthCheck": {"clientMutationId": "d"},
            "deleteHealthCheck": {"clientMutationId": "e"},
        })
    );
}

#[tokio::test]
async fn the_ids_of_a_resource_are_the_ones_it_holds() {
    use super::{EmptyResponse, Node};
    use async_graphql::ID;

    let node = Node::EmptyResponse(EmptyResponse {
        id: ID::from("/api/empty_responses/1"),
    });

    assert!(format!("{node:?}").contains("/api/empty_responses/1"));
}

#[test]
fn the_iterable_scalar_passes_any_value_through() {
    use super::Iterable;
    use async_graphql::ScalarType as _;

    let value = Value::from_json(json!({"a": [1, 2]})).unwrap();

    let parsed = Iterable::parse(value.clone()).unwrap();

    assert_eq!(parsed.to_value(), value);
}
