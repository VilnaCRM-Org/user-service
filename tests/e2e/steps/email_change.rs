//! Steps of the e-mail change scenarios (`user_graphql_operations.feature`,
//! `profile_changes_without_password.feature`), in the wording of the PHP `UserContext` and
//! `UserGraphQLMutationContext`.
//!
//! The PHP suite read the plaintext tokens from the events of the request; here the step that
//! sets a change up names both tokens and only their digests reach the database, as in the
//! service.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]

use cucumber::{given, then};
use serde_json::Value;
use shared_domain::{Clock as _, Uuid};
use sqlx::Row as _;
use user_domain::credential::TokenHash as _;
use user_domain::email_change::{EmailChangeRequest, RequestedChange};
use user_domain::user::normalize_email;
use user_infrastructure::crypto::Sha256TokenHash;
use user_infrastructure::persistence::email_change_requests::replace_on;

use crate::world::AppWorld;

/// The string literal of GraphQL for `text`.
fn literal(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

#[given(
    expr = "user with id {string} has a pending email change to {string} with confirmation token {string} and cancellation token {string}"
)]
async fn pending_email_change(
    world: &mut AppWorld,
    id: String,
    new_email: String,
    confirmation_token: String,
    cancellation_token: String,
) {
    let mut connection = world.connect().await;
    let old_email: String = sqlx::query("SELECT email FROM users WHERE id::text = $1")
        .bind(&id)
        .fetch_one(&mut connection)
        .await
        .unwrap_or_else(|_| panic!("User with id {id} not found"))
        .get("email");
    sqlx::query(
        "UPDATE users SET pending_email = $2, email_change_seq = email_change_seq + 1 \
         WHERE id::text = $1",
    )
    .bind(&id)
    .bind(&new_email)
    .execute(&mut connection)
    .await
    .expect("the pending address is stored");
    let sequence: i64 = sqlx::query("SELECT email_change_seq FROM users WHERE id::text = $1")
        .bind(&id)
        .fetch_one(&mut connection)
        .await
        .expect("the counter is read")
        .get("email_change_seq");
    let hash = Sha256TokenHash::new();
    let request = EmailChangeRequest {
        sequence,
        ..EmailChangeRequest::issue(
            RequestedChange {
                confirmation_token_hash: hash.digest(&confirmation_token),
                cancellation_token_hash: hash.digest(&cancellation_token),
                user_id: Uuid::parse(&id).expect("the user id is a UUID"),
                old_email,
                new_email,
            },
            world.fakes().clock.now(),
        )
    };
    replace_on(&mut connection, &request)
        .await
        .expect("the request is stored");
}

#[given(expr = "confirming email change with token {string} via graphQL")]
fn confirming_via_graphql(world: &mut AppWorld, token: String) {
    world.draft.mutation = Some(format!(
        "confirmEmailChangeUser(input: {{token: {}}})",
        literal(&token)
    ));
    world.draft.selection = vec!["id".to_owned()];
}

#[given(expr = "cancelling email change with token {string} via graphQL")]
fn cancelling_via_graphql(world: &mut AppWorld, token: String) {
    world.draft.mutation = Some(format!(
        "cancelEmailChangeUser(input: {{token: {}}})",
        literal(&token)
    ));
    world.draft.selection = vec!["id".to_owned()];
}

async fn pending_email_of(world: &mut AppWorld, id: &str) -> Option<String> {
    let mut connection = world.connect().await;
    sqlx::query("SELECT pending_email FROM users WHERE id::text = $1")
        .bind(id)
        .fetch_one(&mut connection)
        .await
        .unwrap_or_else(|_| panic!("User with id {id} not found"))
        .get("pending_email")
}

#[then(expr = "user with id {string} should have pending email {string}")]
async fn should_have_pending_email(world: &mut AppWorld, id: String, email: String) {
    assert_eq!(pending_email_of(world, &id).await, Some(email));
}

#[then(expr = "user with id {string} should have no pending email")]
async fn should_have_no_pending_email(world: &mut AppWorld, id: String) {
    assert_eq!(pending_email_of(world, &id).await, None);
}

async fn requests_of(world: &mut AppWorld, id: &str) -> Vec<String> {
    let mut connection = world.connect().await;
    sqlx::query("SELECT new_email FROM email_change_requests WHERE user_id = $1")
        .bind(id)
        .fetch_all(&mut connection)
        .await
        .expect("the requests are read")
        .iter()
        .map(|row| row.get("new_email"))
        .collect()
}

#[then(expr = "an email change request of user with id {string} to {string} should exist")]
async fn request_should_exist(world: &mut AppWorld, id: String, email: String) {
    assert_eq!(
        requests_of(world, &id)
            .await
            .iter()
            .map(|stored| normalize_email(stored))
            .collect::<Vec<_>>(),
        [normalize_email(&email)]
    );
}

#[then(expr = "no email change request of user with id {string} should exist")]
async fn no_request_should_exist(world: &mut AppWorld, id: String) {
    assert_eq!(requests_of(world, &id).await.len(), 0);
}
