use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};
use serde_json::json;
use shared_application::graphql::Resource as _;

use super::User;
use crate::query::get_user::UserView;

fn view() -> UserView {
    UserView {
        id: "8be90127-9840-4235-a6da-39b8debfb220".to_owned(),
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        confirmed: true,
        has_password: false,
        pending_email: Some("b@example.com".to_owned()),
        two_factor_enabled: None,
        avatar_url: Some("https://cdn.example.com/k.webp".to_owned()),
    }
}

struct Probe;

#[Object]
impl Probe {
    async fn user(&self) -> User {
        User::from(&view())
    }
}

#[tokio::test]
async fn every_field_follows_the_view() {
    let schema = Schema::build(Probe, EmptyMutation, EmptySubscription).finish();

    let response = schema
        .execute("{ user { id confirmed twoFactorEnabled hasPassword pendingEmail avatarUrl email initials } }")
        .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        serde_json::to_value(&response.data).unwrap(),
        json!({ "user": {
            "id": "/api/users/8be90127-9840-4235-a6da-39b8debfb220",
            "confirmed": true,
            "twoFactorEnabled": null,
            "hasPassword": false,
            "pendingEmail": "b@example.com",
            "avatarUrl": "https://cdn.example.com/k.webp",
            "email": "a@example.com",
            "initials": "AB"
        }})
    );
}

#[test]
fn the_resource_is_named_user() {
    assert_eq!(User::NAME, "User");
}

#[test]
fn only_has_password_has_a_description_and_the_type_has_none() {
    let sdl = Schema::build(Probe, EmptyMutation, EmptySubscription)
        .finish()
        .sdl();

    assert!(sdl.contains("type User {"), "{sdl}");
    let block = sdl
        .split("type User {")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .unwrap_or_default();
    assert_eq!(block.matches('"').count(), 6, "{block}");
    assert!(
        sdl.contains(
            "Whether the account has a password set (false for social sign-in only accounts)."
        ),
        "{sdl}"
    );
}
