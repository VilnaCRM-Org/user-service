//! Steps of `user_two_factor_enabled.feature`: the `twoFactorEnabled` member of the user on REST and on `GraphQL`,
//! in the wording of the PHP `UserGraphQLTwoFactorEnabledContext` and `UserResponseContext`.
//!
//! The two query steps (`getting user with id`, `getting collection of users`) are the ones that the user
//! operation features share; this module defines them for the scenarios of this feature only until the user
//! operation steps land.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use cucumber::{given, then};
use serde_json::Value;

use crate::steps::users::literal;
use crate::world::AppWorld;

#[given("requesting to return user's id and twoFactorEnabled")]
fn requesting_id_and_two_factor(world: &mut AppWorld) {
    world.draft.selection = vec!["id".to_owned(), "twoFactorEnabled".to_owned()];
}

#[given(expr = "getting user with id {string}")]
fn getting_user(world: &mut AppWorld, id: String) {
    world.draft.query = Some(format!(
        "user(id: {})",
        literal(&format!("/api/users/{id}"))
    ));
}

#[given("getting collection of users")]
fn getting_the_collection(world: &mut AppWorld) {
    world.draft.query = Some("users(first: 1)".to_owned());
}

/// What the boolean text of a step stands for.
fn flag(expected: &str) -> Value {
    Value::Bool(expected.eq_ignore_ascii_case("true"))
}

/// `data.<first field>` of the answer.
fn answer(world: &AppWorld) -> Value {
    let json = world.reply().json();
    json.pointer("/data")
        .and_then(Value::as_object)
        .and_then(|data| data.values().next())
        .cloned()
        .unwrap_or_else(|| panic!("no data in {}", world.reply().body))
}

#[then(expr = "the queried user's twoFactorEnabled should be {string}")]
fn queried_user_flag(world: &mut AppWorld, expected: String) {
    assert_eq!(
        answer(world)["twoFactorEnabled"],
        flag(&expected),
        "body: {}",
        world.reply().body
    );
}

#[then(expr = "the listed user's twoFactorEnabled should be {string}")]
fn listed_user_flag(world: &mut AppWorld, expected: String) {
    assert_eq!(
        answer(world).pointer("/edges/0/node/twoFactorEnabled"),
        Some(&flag(&expected)),
        "body: {}",
        world.reply().body
    );
}

#[then("the created user's twoFactorEnabled should be null without errors")]
fn created_user_flag_is_null(world: &mut AppWorld) {
    let json = world.reply().json();
    assert!(
        json.get("errors").is_none_or(Value::is_null),
        "body: {}",
        world.reply().body
    );
    assert_eq!(
        answer(world).pointer("/user/twoFactorEnabled"),
        Some(&Value::Null),
        "body: {}",
        world.reply().body
    );
}

#[then(expr = "the first listed user's twoFactorEnabled should be {word}")]
fn first_listed_user_flag(world: &mut AppWorld, expected: String) {
    assert_eq!(
        world.reply().json().pointer("/0/twoFactorEnabled"),
        Some(&flag(&expected)),
        "body: {}",
        world.reply().body
    );
}
