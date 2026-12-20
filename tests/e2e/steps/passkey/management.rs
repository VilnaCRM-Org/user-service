//! Steps of the list and the removal of the passkeys of a signed-in user
//! (`passkey_management.feature`), on top of the software authenticator of the registration steps.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use cucumber::{given, then, when};
use serde_json::{Value, json};

use crate::world::AppWorld;

/// The identifier of the passkey of `email` that is labelled `label`.
async fn passkey_id(world: &mut AppWorld, email: &str, label: &str) -> String {
    sqlx::query_scalar(
        "SELECT p.id::text FROM passkey_credentials p JOIN users u ON p.user_id = u.id::text \
         WHERE lower(u.email) = lower($1) AND p.label = $2",
    )
    .bind(email)
    .bind(label)
    .fetch_one(&mut world.connect().await)
    .await
    .unwrap_or_else(|_| panic!("passkey {label} of {email} not found"))
}

/// Sends `DELETE /api/passkeys/{id}` with `body`.
async fn remove(world: &mut AppWorld, id: &str, body: &Value) {
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    world
        .send(
            "DELETE",
            &format!("/api/passkeys/{id}"),
            Some("application/json"),
            &body,
        )
        .await;
}

#[when("the signed-in passkey user lists their passkeys")]
async fn lists_passkeys(world: &mut AppWorld) {
    world.send("GET", "/api/passkeys", None, "").await;
}

#[when(expr = "the signed-in passkey user {string} removes the passkey labelled {string}")]
async fn removes_labelled(world: &mut AppWorld, email: String, label: String) {
    let id = passkey_id(world, &email, &label).await;
    remove(world, &id, &Value::Null).await;
}

#[when(
    expr = "the signed-in passkey user {string} removes the passkey labelled {string} with the two-factor code {string}"
)]
async fn removes_labelled_with_code(
    world: &mut AppWorld,
    email: String,
    label: String,
    code: String,
) {
    let id = passkey_id(world, &email, &label).await;
    remove(world, &id, &json!({ "twoFactorCode": code })).await;
}

#[when(expr = "the signed-in passkey user removes the passkey labelled {string} of user {string}")]
async fn removes_foreign(world: &mut AppWorld, label: String, owner: String) {
    let id = passkey_id(world, &owner, &label).await;
    remove(world, &id, &Value::Null).await;
}

#[when("the signed-in passkey user removes a passkey that does not exist")]
async fn removes_unknown(world: &mut AppWorld) {
    remove(world, "018dd6ba-e901-7a8c-b27d-65d122caca6d", &Value::Null).await;
}

#[given(expr = "the sign-in of the passkey user {string} is {int} minutes old")]
#[when(expr = "the sign-in of the passkey user {string} is {int} minutes old")]
async fn sign_in_is_old(world: &mut AppWorld, email: String, minutes: i64) {
    sqlx::query(
        "UPDATE auth_sessions SET created_at = created_at - make_interval(mins => $2::int) \
         WHERE user_id = (SELECT id::text FROM users WHERE lower(email) = lower($1))",
    )
    .bind(&email)
    .bind(i32::try_from(minutes).expect("a few minutes"))
    .execute(&mut world.connect().await)
    .await
    .expect("the sessions are aged");
}

#[then(expr = "the passkey list should hold {int} passkeys")]
fn list_holds(world: &mut AppWorld, expected: usize) {
    let list = world.reply().json();
    assert_eq!(list.as_array().expect("a list").len(), expected, "{list}");
}

#[then(expr = "the passkey list should name the label {string}")]
fn list_names(world: &mut AppWorld, label: String) {
    let list = world.reply().json();
    assert!(
        list.as_array()
            .expect("a list")
            .iter()
            .any(|passkey| passkey["label"] == label),
        "{list}"
    );
}

#[then("every listed passkey should have an id, a label and a creation date only")]
fn list_fields(world: &mut AppWorld) {
    let list = world.reply().json();
    for passkey in list.as_array().expect("a list") {
        let mut keys: Vec<&str> = passkey
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert!(
            keys == ["createdAt", "id", "label"]
                || keys == ["createdAt", "id", "label", "lastUsedAt"],
            "{keys:?}"
        );
    }
}
