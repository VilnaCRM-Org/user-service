use async_graphql::{EmptyMutation, EmptySubscription, ID, Object, Schema};

use super::{DeleteUserPayload, DeleteUserPayloadData, removed};

struct Query;

#[Object]
impl Query {
    async fn payload(&self) -> DeleteUserPayload {
        removed("/api/users/abc", Some("m".to_owned()))
    }
}

fn schema() -> Schema<Query, EmptyMutation, EmptySubscription> {
    Schema::build(Query, EmptyMutation, EmptySubscription).finish()
}

#[test]
fn the_payload_names_the_removed_user_and_echoes_the_client_mutation_id() {
    let payload = removed("/api/users/abc", Some("m".to_owned()));

    assert_eq!(
        payload,
        DeleteUserPayload {
            user: Some(DeleteUserPayloadData {
                id: ID::from("/api/users/abc")
            }),
            client_mutation_id: Some("m".to_owned()),
        }
    );
}

#[test]
fn the_schema_has_the_two_types_of_the_contract() {
    let sdl = schema().sdl();

    assert!(sdl.contains("type deleteUserPayload {"), "{sdl}");
    assert!(sdl.contains("user: deleteUserPayloadData"), "{sdl}");
    assert!(sdl.contains("clientMutationId: String"), "{sdl}");
    assert!(sdl.contains("type deleteUserPayloadData {"), "{sdl}");
    assert!(sdl.contains("Deletes a User."), "{sdl}");
}

#[tokio::test]
async fn the_fields_resolve_to_what_the_payload_holds() {
    let response = schema()
        .execute("{ payload { clientMutationId user { id } } }")
        .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        serde_json::to_value(&response.data).unwrap(),
        serde_json::json!({"payload": {
            "clientMutationId": "m", "user": {"id": "/api/users/abc"}
        }})
    );
}
