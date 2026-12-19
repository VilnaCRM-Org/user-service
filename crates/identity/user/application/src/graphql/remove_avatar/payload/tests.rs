use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};

use super::RemoveAvatarUserPayload;
use crate::graphql::get_user::user::User;
use crate::query::get_user::UserView;

struct Query;

fn payload() -> RemoveAvatarUserPayload {
    let view = UserView {
        id: "abc".to_owned(),
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        confirmed: true,
        has_password: true,
        pending_email: None,
        two_factor_enabled: Some(false),
        avatar_url: None,
    };
    RemoveAvatarUserPayload {
        user: Some(User::from(&view)),
        client_mutation_id: Some("m".to_owned()),
    }
}

#[Object]
impl Query {
    async fn payload(&self) -> RemoveAvatarUserPayload {
        payload()
    }
}

fn schema() -> Schema<Query, EmptyMutation, EmptySubscription> {
    Schema::build(Query, EmptyMutation, EmptySubscription).finish()
}

#[test]
fn the_schema_has_the_type_of_the_contract() {
    let sdl = schema().sdl();

    assert!(sdl.contains("type removeAvatarUserPayload {"), "{sdl}");
    assert!(sdl.contains("user: User"), "{sdl}");
    assert!(sdl.contains("clientMutationId: String"), "{sdl}");
    assert!(sdl.contains("RemoveAvatars a User."), "{sdl}");
}

#[tokio::test]
async fn the_fields_resolve_to_what_the_payload_holds() {
    let response = schema()
        .execute("{ payload { clientMutationId user { id avatarUrl } } }")
        .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        serde_json::to_value(&response.data).unwrap(),
        serde_json::json!({"payload": {
            "clientMutationId": "m", "user": {"id": "/api/users/abc", "avatarUrl": null}
        }})
    );
}
