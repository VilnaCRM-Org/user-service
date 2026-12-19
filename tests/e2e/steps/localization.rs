//! Steps of the localisation features that no other module defines.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]

use cucumber::given;
use serde_json::json;

use crate::steps::users::literal;
use crate::world::AppWorld;

/// The IRI of a user, as GraphQL names it.
fn iri(id: &str) -> String {
    format!("/api/users/{id}")
}

#[given("updating user with a blank oldPassword")]
fn updating_user_with_a_blank_old_password(world: &mut AppWorld) {
    world.draft.body = Some(json!({"oldPassword": ""}).to_string());
}

#[given(expr = "confirming user with token {string} via graphQl")]
fn confirming_user_via_graphql(world: &mut AppWorld, token: String) {
    world.draft.mutation = Some(format!(
        "confirmUser(input: {{token: {}}})",
        literal(&token)
    ));
}

#[given(expr = "resending email to user with id {string}")]
fn resending_email_via_graphql(world: &mut AppWorld, id: String) {
    world.draft.mutation = Some(format!(
        "resendEmailToUser(input: {{id: {}}})",
        literal(&iri(&id))
    ));
}

#[given(expr = "deleting user with id {string}")]
fn deleting_user_via_graphql(world: &mut AppWorld, id: String) {
    world.draft.mutation = Some(format!("deleteUser(input: {{id: {}}})", literal(&iri(&id))));
}
