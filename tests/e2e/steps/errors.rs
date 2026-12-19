//! Steps of `error_format.feature` and `graphql_error_codes.feature`, in the wording of the PHP
//! `ResponseDetailContext`, `UserGraphQLErrorCodeContext` and `SignInSecurityContext`: the status member
//! of a problem document and the path, the retry time and the violations of a GraphQL error.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use cucumber::{given, then};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use user_domain::user::normalize_email;

use crate::world::AppWorld;

/// The first error of the GraphQL response.
fn first_error(world: &AppWorld) -> Value {
    world
        .reply()
        .json()
        .pointer("/errors/0")
        .cloned()
        .unwrap_or_else(|| panic!("no GraphQL error, body: {}", world.reply().body))
}

/// A member of the extensions of the first GraphQL error.
fn extension(world: &AppWorld, name: &str) -> Value {
    first_error(world)
        .pointer(&format!("/extensions/{name}"))
        .cloned()
        .unwrap_or_else(|| panic!("no `{name}` extension, body: {}", world.reply().body))
}

#[then(expr = "the RFC {int} {string} field should be {int}")]
fn problem_status_is(world: &mut AppWorld, rfc: u16, field: String, status: u16) {
    assert_eq!(rfc, 7807, "only RFC 7807 documents are problem documents");
    assert_eq!(field.trim_matches(['"', '\'']), "status");
    assert_eq!(
        world.reply().json().get("status"),
        Some(&json!(status)),
        "body: {}",
        world.reply().body
    );
}

#[then(expr = "the graphql error should have the path {string}")]
fn error_has_path(world: &mut AppWorld, operation: String) {
    let error = first_error(world);
    assert!(error.get("message").is_some(), "no message in {error}");
    assert_eq!(error.get("path"), Some(&json!([operation])));
}

#[then("the graphql error retryAt should be an ISO 8601 timestamp")]
fn retry_at_is_a_timestamp(world: &mut AppWorld) {
    let retry_at = extension(world, "retryAt");
    let text = retry_at.as_str().expect("retryAt is text");
    assert!(
        OffsetDateTime::parse(text, &Rfc3339).is_ok(),
        "`{text}` is no ISO 8601 timestamp"
    );
}

#[then(expr = "the graphql violation for path {string} should have the code {string}")]
fn violation_has_code(world: &mut AppWorld, path: String, code: String) {
    let violations = extension(world, "violations");
    let violation = violations
        .as_array()
        .and_then(|violations| {
            violations
                .iter()
                .find(|violation| violation.get("path") == Some(&json!(path)))
        })
        .unwrap_or_else(|| panic!("no violation for path \"{path}\" in {violations}"));
    assert!(violation.get("message").is_some());
    assert_eq!(violation.get("code"), Some(&json!(code)));
}

#[given(expr = "user {string} does not have 2FA enabled")]
async fn user_without_two_factor(world: &mut AppWorld, email: String) {
    let mut connection = world.connect().await;
    sqlx::query(
        "UPDATE users SET two_factor_enabled = false, two_factor_secret = NULL \
         WHERE normalized_email = $1",
    )
    .bind(normalize_email(&email))
    .execute(&mut connection)
    .await
    .expect("the second factor is switched off");
    sqlx::query(
        "DELETE FROM recovery_codes \
         WHERE user_id = (SELECT id::text FROM users WHERE normalized_email = $1)",
    )
    .bind(normalize_email(&email))
    .execute(&mut connection)
    .await
    .expect("the recovery codes are removed");
}
