use super::{SUCCESS_ID, SUCCESS_IRI, SignOutUserPayload, SignOutUserPayloadData};

#[test]
fn the_payload_is_the_success_payload_of_php() {
    let payload = SignOutUserPayload::of(Some("abc".to_owned()));

    let data = payload.user.unwrap();
    assert_eq!(data.id.as_str(), SUCCESS_IRI);
    assert_eq!(data.raw_id, SUCCESS_ID);
    assert!(data.success);
    assert_eq!(payload.client_mutation_id.as_deref(), Some("abc"));
}

#[test]
fn the_client_mutation_id_may_be_absent() {
    assert_eq!(SignOutUserPayload::of(None).client_mutation_id, None);
}

struct Root(SignOutUserPayloadData);

#[async_graphql::Object]
impl Root {
    async fn payload(&self) -> SignOutUserPayloadData {
        self.0.clone()
    }
}

#[tokio::test]
async fn the_success_flag_is_the_one_the_payload_holds() {
    let data = SignOutUserPayloadData {
        id: async_graphql::ID::from("/iri"),
        raw_id: "raw".to_owned(),
        success: false,
    };
    let schema = async_graphql::Schema::build(
        Root(data),
        async_graphql::EmptyMutation,
        async_graphql::EmptySubscription,
    )
    .finish();

    let response = schema.execute("{ payload { id _id success } }").await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        response.data.into_json().unwrap(),
        serde_json::json!({"payload": {"id": "/iri", "_id": "raw", "success": false}})
    );
}
