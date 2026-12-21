//! Steps of `user_operations.feature`, `user_graphql_operations.feature` and
//! `profile_changes_without_password.feature`, in the wording of the PHP `UserContext`,
//! `UserResponseContext`, `UserGraphQLQueryContext`, `UserGraphQLMutationContext`,
//! `UserGraphQLResponseContext`, `UserProfileChangeContext` and `UserProfileChangeAssertionContext`:
//! the stored state of an account, the query documents, and the answers of the operations.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use std::time::Duration;

use cucumber::{given, then};
use serde_json::{Value, json};
use shared_domain::Clock as _;
use time::OffsetDateTime;
use user_domain::credential::TokenHash as _;
use user_infrastructure::crypto::Sha256TokenHash;

use crate::steps::profile::RECOVERY_CODE;
use crate::steps::sign_in::{DEFAULT_TOTP_SECRET, totp_code};
use crate::steps::users::literal;
use crate::world::AppWorld;

/// The IRI of a user, as GraphQL names it.
fn iri(id: &str) -> String {
    format!("/api/users/{id}")
}

/// A stored column of the account `id`.
async fn column<T>(world: &mut AppWorld, id: &str, column: &str) -> T
where
    T: for<'row> sqlx::Decode<'row, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send + Unpin,
{
    // The column names are the literals of the callers in this file.
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {column} FROM users WHERE id::text = $1"
    )))
    .bind(id)
    .fetch_one(&mut world.connect().await)
    .await
    .unwrap_or_else(|_| panic!("user {id} not found"))
}

#[given(expr = "user with id {string} is confirmed")]
async fn user_is_confirmed(world: &mut AppWorld, id: String) {
    let touched = sqlx::query("UPDATE users SET confirmed = true WHERE id::text = $1")
        .bind(&id)
        .execute(&mut world.connect().await)
        .await
        .expect("the flag is stored")
        .rows_affected();
    assert_eq!(touched, 1, "User with id {id} not found");
}

#[given(expr = "user with id {string} no longer exists")]
async fn user_no_longer_exists(world: &mut AppWorld, id: String) {
    sqlx::query("DELETE FROM users WHERE id::text = $1")
        .bind(&id)
        .execute(&mut world.connect().await)
        .await
        .expect("the user is deleted");
}

#[given(expr = "user with id {string} has confirmation token {string}")]
async fn user_has_confirmation_token(world: &mut AppWorld, id: String, token: String) {
    let email: String = column(world, &id, "email").await;
    let now = world.fakes().clock.now();
    let expires = OffsetDateTime::from(
        now.checked_add(Duration::from_hours(24))
            .expect("the token expires before the end of time"),
    );
    sqlx::query(
        "INSERT INTO confirmation_tokens (token_hash, user_id, email, times_sent, \
         allowed_to_send_after, expires_at) VALUES ($1, $2, $3, 1, $4, $5) \
         ON CONFLICT (user_id) DO UPDATE SET token_hash = EXCLUDED.token_hash, \
         email = EXCLUDED.email, expires_at = EXCLUDED.expires_at",
    )
    .bind(Sha256TokenHash::new().digest(&token))
    .bind(&id)
    .bind(email)
    .bind(OffsetDateTime::from(now))
    .bind(expires)
    .execute(&mut world.connect().await)
    .await
    .expect("the token is stored");
}

#[given(expr = "the password hash of user with id {string} is remembered")]
async fn remember_password_hash(world: &mut AppWorld, id: String) {
    let hash: String = column(world, &id, "password").await;
    world.draft.remembered_hash = Some((id, hash));
}

#[then(expr = "the password hash of user with id {string} should be unchanged")]
async fn password_hash_is_unchanged(world: &mut AppWorld, id: String) {
    let (remembered_id, remembered) = world
        .draft
        .remembered_hash
        .clone()
        .expect("The hash was not remembered.");
    assert_eq!(remembered_id, id, "another hash was remembered");
    assert_eq!(column::<String>(world, &id, "password").await, remembered);
}

#[then(expr = "user with id {string} should have email {string}")]
async fn user_has_email(world: &mut AppWorld, id: String, email: String) {
    assert_eq!(column::<String>(world, &id, "email").await, email);
}

#[then(expr = "user with id {string} should have initials {string}")]
async fn user_has_initials(world: &mut AppWorld, id: String, initials: String) {
    assert_eq!(column::<String>(world, &id, "initials").await, initials);
}

#[then(expr = "user with id {string} should be confirmed")]
async fn user_should_be_confirmed(world: &mut AppWorld, id: String) {
    assert!(column::<bool>(world, &id, "confirmed").await);
}

// REST answers.

#[then(expr = "user with id {string} should be returned")]
fn user_with_id_is_returned(world: &mut AppWorld, id: String) {
    let json = world.reply().json();
    assert_eq!(
        json.get("id").and_then(Value::as_str),
        Some(id.as_str()),
        "body: {}",
        world.reply().body
    );
    for member in ["email", "initials", "confirmed"] {
        assert!(json.get(member).is_some(), "no {member} in {json}");
    }
    assert!(json.get("password").is_none());
}

#[then(expr = "the user should have {string} set to {string}")]
fn user_field_is(world: &mut AppWorld, field: String, value: String) {
    let expected = match value.to_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => true,
        "false" | "0" | "no" | "off" => false,
        _ => panic!("Unsupported boolean value \"{value}\" in assertion."),
    };
    assert_eq!(
        world.reply().json().get(&field),
        Some(&Value::Bool(expected)),
        "body: {}",
        world.reply().body
    );
}

#[then("user should be timed out")]
fn user_is_timed_out(world: &mut AppWorld) {
    let detail = world.reply().json();
    assert!(
        detail
            .get("detail")
            .and_then(Value::as_str)
            .is_some_and(|text| text.contains("Cannot send new email till")),
        "body: {}",
        world.reply().body
    );
}

#[given(expr = "updating user with {word} {string} only")]
fn updating_one_member_only(world: &mut AppWorld, member: String, value: String) {
    world.draft.body = Some(json!({ member: value }).to_string());
}

#[given(expr = "updating user with email {string} and oldPassword {string}")]
fn updating_email_with_password(world: &mut AppWorld, email: String, old_password: String) {
    world.draft.body = Some(json!({"email": email, "oldPassword": old_password}).to_string());
}

#[given(expr = "updating user with email {string} and a valid two-factor code")]
fn updating_email_with_code(world: &mut AppWorld, email: String) {
    world.draft.body = Some(json!({"email": email, "twoFactorCode": RECOVERY_CODE}).to_string());
}

#[given(expr = "updating user with email {string} and the current TOTP code")]
fn updating_email_with_totp_code(world: &mut AppWorld, email: String) {
    let code = totp_code(DEFAULT_TOTP_SECRET, world.now());
    world.draft.body = Some(json!({"email": email, "twoFactorCode": code}).to_string());
}

// GraphQL updates.

/// Puts the mutation `field` with the input `members` together; `expected` are the values that the
/// answer must carry for the selected fields.
fn prepare(world: &mut AppWorld, field: &str, members: &[(&str, &str)], expected: &[(&str, &str)]) {
    let input = members
        .iter()
        .map(|(name, value)| format!("{name}: {}", literal(value)))
        .collect::<Vec<_>>()
        .join(", ");
    world.draft.mutation = Some(format!("{field}(input: {{{input}}})"));
    world.draft.query = None;
    world.draft.expected = expected
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
}

#[given(expr = "updating user with id {string} to new initials {string} without password")]
fn update_initials_without_password(world: &mut AppWorld, id: String, initials: String) {
    let id = iri(&id);
    prepare(
        world,
        "updateUser",
        &[("id", &id), ("initials", &initials)],
        &[("id", &id), ("initials", &initials)],
    );
}

#[given(expr = "updating user with id {string} to new email {string} without password")]
fn update_email_without_password(world: &mut AppWorld, id: String, email: String) {
    let id = iri(&id);
    prepare(
        world,
        "updateUser",
        &[("id", &id), ("email", &email)],
        &[("id", &id)],
    );
}

#[given(expr = "updating user with id {string} to new email {string} with a valid two-factor code")]
fn update_email_with_code(world: &mut AppWorld, id: String, email: String) {
    let id = iri(&id);
    prepare(
        world,
        "updateUser",
        &[
            ("id", &id),
            ("email", &email),
            ("twoFactorCode", RECOVERY_CODE),
        ],
        &[("id", &id)],
    );
}

#[given(expr = "updating user with id {string} to new password {string} without password")]
fn update_password_without_password(world: &mut AppWorld, id: String, password: String) {
    let id = iri(&id);
    prepare(
        world,
        "updateUser",
        &[("id", &id), ("newPassword", &password)],
        &[("id", &id)],
    );
}

#[given(expr = "updating user with id {string} and password {string} to new initials {string}")]
fn update_initials(world: &mut AppWorld, id: String, password: String, initials: String) {
    let id = iri(&id);
    prepare(
        world,
        "updateUser",
        &[
            ("id", &id),
            ("password", &password),
            ("initials", &initials),
        ],
        &[("id", &id), ("initials", &initials)],
    );
}

#[given(expr = "updating user with id {string} and password {string} to new password {string}")]
fn update_password(world: &mut AppWorld, id: String, password: String, new_password: String) {
    let id = iri(&id);
    prepare(
        world,
        "updateUser",
        &[
            ("id", &id),
            ("password", &password),
            ("newPassword", &new_password),
        ],
        &[("id", &id)],
    );
}

#[given(
    expr = "updating user with id {string} and password {string} to new password {string} with initials {string}"
)]
fn update_password_and_initials(
    world: &mut AppWorld,
    id: String,
    password: String,
    new_password: String,
    initials: String,
) {
    let id = iri(&id);
    prepare(
        world,
        "updateUser",
        &[
            ("id", &id),
            ("password", &password),
            ("newPassword", &new_password),
            ("initials", &initials),
        ],
        &[("id", &id), ("initials", &initials)],
    );
}

#[given(
    expr = "updating user with id {string} and password {string} to email {string} and initials {string}"
)]
fn update_email_and_initials(
    world: &mut AppWorld,
    id: String,
    password: String,
    email: String,
    initials: String,
) {
    let id = iri(&id);
    prepare(
        world,
        "updateUser",
        &[
            ("id", &id),
            ("email", &email),
            ("password", &password),
            ("initials", &initials),
        ],
        &[("id", &id), ("email", &email), ("initials", &initials)],
    );
}

// The selections and the queries.

/// Replaces the selection with `fields`.
fn select(world: &mut AppWorld, fields: &[&str]) {
    world.draft.selection = fields.iter().map(|field| (*field).to_owned()).collect();
}

#[given("requesting to return user's id and initials")]
fn requesting_id_and_initials(world: &mut AppWorld) {
    select(world, &["id", "initials"]);
}

#[given("requesting to return user's id, email and initials")]
fn requesting_id_email_and_initials(world: &mut AppWorld) {
    select(world, &["id", "email", "initials"]);
}

#[given("requesting to return user's id, email, initials and confirmed status")]
fn requesting_id_email_initials_and_confirmed(world: &mut AppWorld) {
    select(world, &["id", "email", "initials", "confirmed"]);
}

#[given(expr = "getting user with id {string}")]
fn getting_user(world: &mut AppWorld, id: String) {
    world.draft.query = Some(format!("user(id: {})", literal(&iri(&id))));
}

#[given("getting the current user")]
fn getting_the_current_user(world: &mut AppWorld) {
    world.draft.query = Some("meUser".to_owned());
}

#[given("getting collection of users")]
fn getting_the_collection(world: &mut AppWorld) {
    world.draft.query = Some("users(first: 1)".to_owned());
}

// GraphQL answers.

/// The answer of the operation: `data.<first field>`.
fn answer(world: &AppWorld) -> Value {
    let json = world.reply().json();
    json.pointer("/data")
        .and_then(Value::as_object)
        .and_then(|data| data.values().next())
        .cloned()
        .unwrap_or_else(|| panic!("no data in {}", world.reply().body))
}

/// The user of the answer of a mutation.
fn mutation_user(world: &AppWorld) -> Value {
    match answer(world).get("user") {
        Some(user) if user.is_object() => user.clone(),
        other => panic!("no user ({other:?}) in {}", world.reply().body),
    }
}

/// The user of the answer of a query.
fn query_user(world: &AppWorld) -> Value {
    let user = answer(world);
    assert!(user.is_object(), "no user in {}", world.reply().body);
    user
}

/// The selected fields are all there, and the ones the scenario put in carry what it put in.
fn assert_requested_fields(world: &AppWorld, user: &Value, check_expected: bool) {
    for field in &world.draft.selection {
        assert!(user.get(field).is_some(), "no {field} in {user}");
    }
    if !check_expected {
        return;
    }
    for (field, expected) in &world.draft.expected {
        if world.draft.selection.contains(field) {
            assert_eq!(
                user[field],
                json!(expected),
                "the {field} differs in {user}"
            );
        }
    }
}

#[then("mutation response should return requested fields")]
fn mutation_returns_requested_fields(world: &mut AppWorld) {
    let user = mutation_user(world);
    assert_requested_fields(world, &user, true);
}

#[then("query response should return requested fields")]
fn query_returns_requested_fields(world: &mut AppWorld) {
    let user = query_user(world);
    assert_requested_fields(world, &user, false);
}

#[then(expr = "query response should be the user with id {string}")]
fn query_is_the_user(world: &mut AppWorld, id: String) {
    assert_eq!(query_user(world)["id"], json!(iri(&id)));
}

#[then("query response should contain the user's initials and confirmed status")]
fn query_has_initials_and_confirmed(world: &mut AppWorld) {
    let user = query_user(world);
    assert!(
        user["initials"]
            .as_str()
            .is_some_and(|text| !text.is_empty()),
        "{user}"
    );
    assert!(user["confirmed"].is_boolean(), "{user}");
}

#[then(expr = "query response user {string} should be {string}")]
fn query_user_field_is(world: &mut AppWorld, field: String, expected: String) {
    let user = query_user(world);
    let actual = match user.get(&field) {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => panic!("no field {field} in {user}"),
    };
    assert_eq!(actual, expected);
}

#[then("graphql response should be null")]
fn answer_is_null(world: &mut AppWorld) {
    assert_eq!(answer(world), Value::Null, "body: {}", world.reply().body);
}

#[then("collection of users should be returned")]
fn collection_is_returned(world: &mut AppWorld) {
    let answer = answer(world);
    let edges = answer
        .get("edges")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no edges in {}", world.reply().body));
    for edge in edges {
        for field in &world.draft.selection {
            assert!(edge["node"].get(field).is_some(), "no {field} in {edge}");
        }
    }
}
