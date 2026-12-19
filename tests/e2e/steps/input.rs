//! Steps of `input_validation.feature` and `data_protection.feature`, in the wording of the PHP
//! `AuthenticationInputContext`, `TwoFactorRecoveryStateContext` and `UserRequestContext`: hostile or
//! malformed bodies of the authentication requests, the recovery codes of a user and the read of the
//! signed-in user.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]

use cucumber::given;
use serde_json::{Value, json};
use shared_domain::Clock as _;
use time::OffsetDateTime;
use user_domain::credential::RecoveryCodeHasher as _;
use user_infrastructure::crypto::Argon2RecoveryCodeHasher;

use crate::steps::avatar::user_id;
use crate::steps::sign_in::{DEFAULT_TOTP_SECRET, store_two_factor_secret};
use crate::world::AppWorld;

/// How many recovery codes an account holds.
const RECOVERY_CODES: usize = 8;
/// Where the scenario remembers the plain recovery codes of the account of its e-mail address.
const CODES_KEY: &str = "recovery_codes";

/// Sends `payload` as the JSON body of the next request.
fn json_body(world: &mut AppWorld, payload: &Value) {
    world.set_request_body(payload.to_string());
}

/// Sends `payload` with the `content_type` of the next request.
fn typed_body(world: &mut AppWorld, payload: &Value, content_type: &str) {
    json_body(world, payload);
    world.set_request_content_type(content_type.trim_matches(['"', '\'']));
}

// Sign-in.

#[given(expr = "signing in with an email longer than 255 characters and password {string}")]
fn email_too_long(world: &mut AppWorld, password: String) {
    let email = format!("{}@test.com", "a".repeat(250));
    json_body(world, &json!({"email": email, "password": password}));
}

#[given(expr = "signing in with null email and password {string}")]
fn null_email(world: &mut AppWorld, password: String) {
    json_body(world, &json!({"email": null, "password": password}));
}

#[given(expr = "signing in with email {string} and null password")]
fn null_password(world: &mut AppWorld, email: String) {
    json_body(world, &json!({"email": email, "password": null}));
}

#[given(expr = "signing in with email as integer {int} and password {string}")]
fn integer_email(world: &mut AppWorld, email: i64, password: String) {
    json_body(world, &json!({"email": email, "password": password}));
}

#[given(
    regex = r#"^signing in with email "([^"]*)", password "([^"]*)" and remember_me "?([^"]*?)"?$"#
)]
fn remember_me_value(world: &mut AppWorld, email: String, password: String, remember: String) {
    let remember = match remember.as_str() {
        "false" => json!(false),
        "true" => json!(true),
        other => json!(other),
    };
    json_body(
        world,
        &json!({"email": email, "password": password, "rememberMe": remember}),
    );
}

#[given(
    expr = "signing in with email {string}, password {string} and extra field {string} = {string}"
)]
fn extra_field(
    world: &mut AppWorld,
    email: String,
    password: String,
    field: String,
    value: String,
) {
    json_body(
        world,
        &json!({"email": email, "password": password, field: value}),
    );
}

#[given(expr = "signing in with email {string} and a password of {int} characters")]
fn long_password(world: &mut AppWorld, email: String, length: usize) {
    json_body(
        world,
        &json!({"email": email, "password": "A".repeat(length)}),
    );
}

#[given(expr = "signing in with email {string} and password {string} with Content-Type {string}")]
fn sign_in_with_content_type(
    world: &mut AppWorld,
    email: String,
    password: String,
    content_type: String,
) {
    typed_body(
        world,
        &json!({"email": email, "password": password}),
        &content_type,
    );
}

#[given("sending malformed JSON body to sign-in")]
fn malformed_sign_in(world: &mut AppWorld) {
    world.set_request_body(r#"{"email":"broken""#.to_owned());
}

// Second factor.

#[given(expr = "completing 2FA with pending_session_id {string} and code {string}")]
fn complete_with_session_and_code(world: &mut AppWorld, pending: String, code: String) {
    json_body(
        world,
        &json!({"pendingSessionId": pending, "twoFactorCode": code}),
    );
}

#[given(expr = "completing 2FA with pending_session_id {string} and null code")]
fn complete_with_null_code(world: &mut AppWorld, pending: String) {
    json_body(
        world,
        &json!({"pendingSessionId": pending, "twoFactorCode": null}),
    );
}

#[given(expr = "completing 2FA with pending_session_id {string} and a code of {int} characters")]
fn complete_with_long_code(world: &mut AppWorld, pending: String, length: usize) {
    json_body(
        world,
        &json!({"pendingSessionId": pending, "twoFactorCode": "A".repeat(length)}),
    );
}

#[given(
    expr = "completing 2FA with pending_session_id {string} and code {string} with Content-Type {string}"
)]
fn complete_with_content_type(
    world: &mut AppWorld,
    pending: String,
    code: String,
    content_type: String,
) {
    typed_body(
        world,
        &json!({"pendingSessionId": pending, "twoFactorCode": code}),
        &content_type,
    );
}

#[given("sending malformed JSON body to 2FA completion")]
fn malformed_two_factor(world: &mut AppWorld) {
    world.set_request_body(r#"{"pendingSessionId":"broken""#.to_owned());
}

#[given(expr = "completing 2FA with the stored pending_session_id and code {string}")]
fn complete_with_stored_session(world: &mut AppWorld, code: String) {
    let pending = world
        .sign_in
        .texts
        .get("pending_session_id")
        .cloned()
        .or_else(|| {
            world
                .reply()
                .json()
                .get("pending_session_id")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .expect("a pending_session_id was stored or answered");
    json_body(
        world,
        &json!({"pendingSessionId": pending, "twoFactorCode": code}),
    );
}

#[given("confirming 2FA with null code")]
fn confirm_with_null_code(world: &mut AppWorld) {
    json_body(world, &json!({"twoFactorCode": null}));
}

// Token refresh.

#[given("submitting null refresh token")]
fn null_refresh_token(world: &mut AppWorld) {
    json_body(world, &json!({"refreshToken": null}));
}

#[given(expr = "submitting a refresh token of {int} characters")]
fn long_refresh_token(world: &mut AppWorld, length: usize) {
    json_body(world, &json!({"refreshToken": "A".repeat(length)}));
}

#[given("sending malformed JSON body to token refresh")]
fn malformed_refresh(world: &mut AppWorld) {
    world.set_request_body(r#"{"refreshToken":"broken""#.to_owned());
}

// Recovery codes.

/// The plain recovery code number `index` (from 1) of the accounts that the steps create.
fn recovery_code(index: usize) -> String {
    format!("abcd-000{index}")
}

#[given(regex = r#"^user with email "([^"]*)" has 2FA enabled with recovery codes$"#)]
async fn two_factor_with_recovery_codes(world: &mut AppWorld, email: String) {
    let id = user_id(world, &email).await;
    store_two_factor_secret(world, &email, DEFAULT_TOTP_SECRET).await;
    let hasher = Argon2RecoveryCodeHasher::new();
    let mut connection = world.connect().await;
    sqlx::query("DELETE FROM recovery_codes WHERE user_id = $1")
        .bind(&id)
        .execute(&mut connection)
        .await
        .expect("the old codes are removed");
    for index in 1..=RECOVERY_CODES {
        let hash = hasher
            .hash(&recovery_code(index))
            .await
            .expect("a recovery code hash");
        sqlx::query("INSERT INTO recovery_codes (id, user_id, code_hash) VALUES ($1, $2, $3)")
            .bind(format!("recovery-{id}-{index}"))
            .bind(&id)
            .bind(hash)
            .execute(&mut connection)
            .await
            .expect("the recovery code is stored");
    }
    world.sign_in.texts.insert(CODES_KEY.to_owned(), email);
}

#[given(expr = "{int} of {int} recovery codes for user {string} have been used")]
async fn recovery_codes_used(world: &mut AppWorld, used: usize, total: usize, email: String) {
    assert_eq!(total, RECOVERY_CODES, "an account holds eight codes");
    let id = user_id(world, &email).await;
    let now = OffsetDateTime::from(world.fakes().clock.now());
    for index in 1..=used {
        sqlx::query("UPDATE recovery_codes SET used_at = $1 WHERE id = $2")
            .bind(now)
            .bind(format!("recovery-{id}-{index}"))
            .execute(&mut world.connect().await)
            .await
            .expect("the code is marked used");
    }
}

#[given("completing 2FA with the stored pending_session_id and a valid recovery code")]
async fn complete_with_recovery_code(world: &mut AppWorld) {
    let email = world
        .sign_in
        .texts
        .get(CODES_KEY)
        .cloned()
        .expect("a step gave the user recovery codes");
    let id = user_id(world, &email).await;
    let unused: Option<String> = sqlx::query_scalar(
        "SELECT id FROM recovery_codes WHERE user_id = $1 AND used_at IS NULL ORDER BY id LIMIT 1",
    )
    .bind(&id)
    .fetch_optional(&mut world.connect().await)
    .await
    .expect("the codes are readable");
    let unused = unused.expect("the user has an unused recovery code");
    let index: usize = unused
        .rsplit('-')
        .next()
        .and_then(|index| index.parse().ok())
        .expect("a numbered recovery code");
    complete_with_stored_session(world, recovery_code(index));
}
