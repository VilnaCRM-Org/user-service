//! Steps that fill the buckets of the in-app rate limiters before a request, and the `GraphQL`
//! requests of `rate_limiting.feature`, in the PHP wording.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]

use std::time::SystemTime;

use cucumber::{given, then, when};
use serde_json::{Value, json};
use shared_application::rate_limit::Target;
use shared_domain::Clock as _;
use shared_domain::port::rate_limit::{BucketSpec, TokenBucketStore as _};
use user_domain::user::normalize_email;

use crate::steps::avatar::current_user_id;
use crate::world::{AppWorld, base_config};

/// The address that every scenario request comes from.
const LOOPBACK: &str = "127.0.0.1";
/// The pending two-factor session that the PHP steps create for a user.
const PENDING_SESSION: &str = "some-session";

/// Takes `count` tokens of the bucket of `target`, as `count` requests of that limiter would.
async fn consume(world: &mut AppWorld, target: &Target, count: u32) {
    // `refresh_token` has no variables of its own: it takes the limit of `oauth_token`, as in PHP.
    let name = if target.limiter == "refresh_token" {
        "oauth_token"
    } else {
        target.limiter
    };
    let limit = base_config()
        .rate_limits
        .get(name)
        .expect("the limiter is configured");
    let spec = BucketSpec {
        max_requests: limit.max_requests,
        interval: limit.interval,
    };
    let key = format!("{}:{}", target.limiter, target.key);
    let buckets = world.rate_limit_buckets();
    let now: SystemTime = world.fakes().clock.now();
    for _ in 0..count {
        buckets
            .consume(&key, spec, now)
            .await
            .expect("the buckets answer");
    }
}

/// Takes `count` tokens of `limiter` for the address of every scenario request.
async fn consume_loopback(world: &mut AppWorld, limiter: &'static str, count: u32) {
    consume(world, &Target::ip(limiter, LOOPBACK), count).await;
}

/// Takes `count` tokens of `limiter` for the user that the scenario is signed in as.
async fn consume_current_user(world: &mut AppWorld, limiter: &'static str, count: u32) {
    let subject = current_user_id(world).await;
    consume(world, &Target::user(limiter, &subject), count).await;
}

/// The id of the account of `email`.
async fn user_id(world: &mut AppWorld, email: &str) -> String {
    sqlx::query_scalar::<_, String>("SELECT id::text FROM users WHERE normalized_email = $1")
        .bind(normalize_email(email))
        .fetch_one(&mut world.connect().await)
        .await
        .expect("the account exists")
}

#[given(expr = "{int} anonymous requests have been sent within 1 minute")]
async fn anonymous(world: &mut AppWorld, count: u32) {
    consume_loopback(world, "global_api_anonymous", count).await;
}

#[given(expr = "{int} authenticated requests have been sent within 1 minute")]
async fn authenticated(world: &mut AppWorld, count: u32) {
    consume_loopback(world, "global_api_authenticated", count).await;
}

#[given(expr = "{int} registration requests have been sent from the same IP within 1 minute")]
async fn registration(world: &mut AppWorld, count: u32) {
    consume_loopback(world, "registration", count).await;
}

#[given(expr = "{int} sign-ups have been sent from the same IP today")]
async fn sign_ups(world: &mut AppWorld, count: u32) {
    consume_loopback(world, "signup_mail_ip", count).await;
}

#[given(expr = "{int} sign-up mails have been ordered today")]
async fn signup_mails(world: &mut AppWorld, count: i32) {
    // The stores read the system clock. Tomorrow is filled too, for a scenario that runs over midnight.
    sqlx::query(
        "INSERT INTO signup_mail_days (day, ordered) \
         SELECT (now() AT TIME ZONE 'UTC')::date + ahead, $1 FROM generate_series(0, 1) AS ahead \
         ON CONFLICT (day) DO UPDATE SET ordered = EXCLUDED.ordered",
    )
    .bind(count)
    .execute(&mut world.connect().await)
    .await
    .expect("the day is written");
}

#[then(expr = "{int} mail(s) should be ordered in total")]
async fn ordered_mails(world: &mut AppWorld, count: i64) {
    let ordered: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mail_deliveries")
        .fetch_one(&mut world.connect().await)
        .await
        .expect("the mails are counted");
    assert_eq!(ordered, count);
}

#[when(expr = "the user {string} asks for {int} address changes with the password {string}")]
async fn address_changes(world: &mut AppWorld, id: String, count: u32, password: String) {
    // The scenario may name no bucket, but the limit of the account judges the request all the same.
    world.rate_limit_buckets();
    for number in 1..=count {
        let body = json!({"email": format!("moved{number}@test.com"), "oldPassword": password});
        world
            .send(
                "PATCH",
                &format!("/api/users/{id}"),
                Some("application/json"),
                &body.to_string(),
            )
            .await;
    }
}

#[given(expr = "{int} GET requests to {string} have been sent within 1 minute")]
async fn collection(world: &mut AppWorld, count: u32, path: String) {
    assert!(path.starts_with("/api/users"), "unsupported path {path}");
    consume_loopback(world, "user_collection", count).await;
}

#[given(expr = "{int} PATCH requests for the user have been sent within 1 minute")]
async fn update_current(world: &mut AppWorld, count: u32) {
    consume_current_user(world, "user_update", count).await;
}

#[given(expr = "{int} PATCH requests for user {string} have been sent within 1 minute")]
async fn update_user(world: &mut AppWorld, count: u32, id: String) {
    consume(world, &Target::user("user_update", &id), count).await;
}

#[given(expr = "{int} DELETE requests for the user have been sent within 1 minute")]
async fn delete_current(world: &mut AppWorld, count: u32) {
    consume_current_user(world, "user_delete", count).await;
}

#[given(
    expr = "{int} resend confirmation requests from the same IP have been sent within 1 minute"
)]
async fn resend_from_ip(world: &mut AppWorld, count: u32) {
    consume_loopback(world, "resend_confirmation", count).await;
}

#[given(
    expr = "{int} resend confirmation requests targeting user {string} have been sent within 1 minute"
)]
async fn resend_to_user(world: &mut AppWorld, count: u32, id: String) {
    consume(
        world,
        &Target::user("resend_confirmation_target", &id),
        count,
    )
    .await;
}

#[given(
    expr = "{int} refresh token exchange requests from the same IP have been sent within 1 minute"
)]
async fn refresh(world: &mut AppWorld, count: u32) {
    consume_loopback(world, "refresh_token", count).await;
}

#[given(expr = "{int} email confirmation requests from the same IP have been sent within 1 minute")]
async fn confirmation(world: &mut AppWorld, count: u32) {
    consume_loopback(world, "email_confirmation", count).await;
}

#[given(expr = "{int} sign-in requests from the same IP have been sent within 1 minute")]
async fn sign_in_from_ip(world: &mut AppWorld, count: u32) {
    consume_loopback(world, "signin_ip", count).await;
}

#[given(expr = "{int} sign-in requests for email {string} have been sent within 1 minute")]
async fn sign_in_for_email(world: &mut AppWorld, count: u32, email: String) {
    let email = email.trim().to_lowercase();
    consume(world, &Target::email("signin_email", &email), count).await;
}

#[given(
    expr = "{int} two-factor verification requests for user {string} have been sent within 1 minute"
)]
async fn verification_for_user(world: &mut AppWorld, count: u32, email: String) {
    let id = user_id(world, &email).await;
    let now = i64::try_from(world.now()).expect("a time in range");
    sqlx::query(
        "INSERT INTO pending_two_factor (id, user_id, created_at, expires_at) \
         VALUES ($1, $2, to_timestamp($3), to_timestamp($4))",
    )
    .bind(PENDING_SESSION)
    .bind(&id)
    .bind(now.saturating_sub(10))
    .bind(now.saturating_add(300))
    .execute(&mut world.connect().await)
    .await
    .expect("the pending session is stored");
    consume(world, &Target::user("twofa_verification_user", &id), count).await;
}

#[given(
    expr = "{int} two-factor verification requests from the same IP have been sent within 1 minute"
)]
async fn verification_from_ip(world: &mut AppWorld, count: u32) {
    consume_loopback(world, "twofa_verification_ip", count).await;
}

#[given(expr = "{int} two-factor setup requests have been sent within 1 minute")]
async fn setup(world: &mut AppWorld, count: u32) {
    consume_current_user(world, "twofa_setup", count).await;
}

#[given(expr = "{int} two-factor confirm requests have been sent within 1 minute")]
async fn confirm(world: &mut AppWorld, count: u32) {
    consume_current_user(world, "twofa_confirm", count).await;
}

#[given(expr = "{int} two-factor disable requests have been sent within 1 minute")]
async fn disable(world: &mut AppWorld, count: u32) {
    consume_current_user(world, "twofa_disable", count).await;
}

#[given(expr = "{int} password reset requests for email {string} have been sent within 1 hour")]
async fn reset_for_email(world: &mut AppWorld, count: u32, email: String) {
    consume(world, &Target::email("password_reset", &email), count).await;
}

#[given(
    expr = "{int} password reset confirm requests from the same IP have been sent within 1 minute"
)]
async fn reset_confirm(world: &mut AppWorld, count: u32) {
    consume_loopback(world, "password_reset_confirm", count).await;
}

#[given(expr = "{int} recovery code regeneration requests have been sent within 1 minute")]
async fn recovery_codes(world: &mut AppWorld, count: u32) {
    consume_current_user(world, "recovery_codes", count).await;
}

#[given(expr = "{int} social link start requests have been sent within 1 minute")]
async fn social_link_start(world: &mut AppWorld, count: u32) {
    consume_current_user(world, "social_link_start", count).await;
}

#[given(expr = "{int} social unlink requests have been sent within 1 minute")]
async fn social_unlink(world: &mut AppWorld, count: u32) {
    consume_current_user(world, "social_unlink", count).await;
}

#[given(expr = "{int} signout requests have been sent within 1 minute")]
async fn sign_out(world: &mut AppWorld, count: u32) {
    consume_current_user(world, "signout", count).await;
}

#[given(expr = "{int} signout-all requests have been sent within 1 minute")]
async fn sign_out_all(world: &mut AppWorld, count: u32) {
    consume_current_user(world, "signout_all", count).await;
}

#[given("the sign-in rate limit for IP has been exceeded")]
async fn sign_in_limit_exceeded(world: &mut AppWorld) {
    consume_loopback(world, "signin_ip", 10).await;
}

// Request bodies of the REST steps.

#[given(expr = "confirming user with token {string}")]
fn confirming_user(world: &mut AppWorld, token: String) {
    world.set_request_body(json!({ "token": token }).to_string());
}

#[given(expr = "completing 2FA with pending_session_id {string} and code {string}")]
fn completing_two_factor(world: &mut AppWorld, session: String, code: String) {
    world.set_request_body(
        json!({ "pendingSessionId": session, "twoFactorCode": code }).to_string(),
    );
}

#[given(expr = "confirming 2FA with code {string}")]
fn confirming_two_factor(world: &mut AppWorld, code: String) {
    world.set_request_body(json!({ "twoFactorCode": code }).to_string());
}

#[given(expr = "disabling 2FA with code {string}")]
fn disabling_two_factor(world: &mut AppWorld, code: String) {
    world.set_request_body(json!({ "twoFactorCode": code }).to_string());
}

// GraphQL requests.

/// The string literal of `GraphQL` for `text`.
fn literal(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

/// The body of a mutation `name` (`signIn`, ...) with the input fields `args`.
fn mutation(field: &str, args: &str) -> String {
    format!("{field}(input: {{ {args} }}) {{ user {{ success }} }}")
}

/// The field of the authentication mutation that PHP names `name`.
fn field_of(name: &str) -> String {
    format!("{name}User")
}

async fn send_mutation(world: &mut AppWorld, name: &str, args: &str) {
    let query = format!("mutation {{ {} }}", mutation(&field_of(name), args));
    let body = json!({ "query": query }).to_string();
    world
        .send("POST", "/api/graphql", Some("application/json"), &body)
        .await;
}

#[when(
    expr = "I send a GraphQL mutation {string} with pending_session_id {string} and code {string}"
)]
async fn complete_two_factor(world: &mut AppWorld, name: String, session: String, code: String) {
    let args = format!(
        "pendingSessionId: {}, twoFactorCode: {}",
        literal(&session),
        literal(&code)
    );
    send_mutation(world, &name, &args).await;
}

#[when(expr = "I send a GraphQL mutation {string} with refresh_token {string}")]
async fn refresh_token(world: &mut AppWorld, name: String, token: String) {
    send_mutation(world, &name, &format!("refreshToken: {}", literal(&token))).await;
}

#[when(expr = "I send a GraphQL mutation {string} with token {string} and password {string}")]
async fn confirm_reset(world: &mut AppWorld, name: String, token: String, password: String) {
    let args = format!(
        "token: {}, newPassword: {}",
        literal(&token),
        literal(&password)
    );
    send_mutation(world, &name, &args).await;
}

#[when(
    regex = r#"^I send an application/graphql "([^"]*)" mutation with email "([^"]*)" and password "([^"]*)"$"#
)]
async fn raw_sign_in(world: &mut AppWorld, name: String, email: String, password: String) {
    let args = format!(
        "email: {}, password: {}",
        literal(&email),
        literal(&password)
    );
    let body = format!("mutation {{ {} }}", mutation(&field_of(&name), &args));
    world
        .send("POST", "/api/graphql", Some("application/graphql"), &body)
        .await;
}

/// One request with `count` aliases of the mutation `name`.
async fn send_aliased(world: &mut AppWorld, count: usize, name: &str, args: &str) {
    // The scenario names no bucket, but the limiters judge the request all the same.
    world.rate_limit_buckets();
    let field = field_of(name);
    let aliases: Vec<String> = (0..count)
        .map(|index| format!("call{index}: {}", mutation(&field, args)))
        .collect();
    let body = json!({ "query": format!("mutation {{ {} }}", aliases.join(" ")) }).to_string();
    world
        .send("POST", "/api/graphql", Some("application/json"), &body)
        .await;
}

#[when(
    regex = r#"^I send one GraphQL request with (\d+) aliased "([^"]*)" mutations for email "([^"]*)" and password "([^"]*)"$"#
)]
async fn aliased_sign_in(
    world: &mut AppWorld,
    count: usize,
    name: String,
    email: String,
    password: String,
) {
    let args = format!(
        "email: {}, password: {}",
        literal(&email),
        literal(&password)
    );
    send_aliased(world, count, &name, &args).await;
}

#[when(
    regex = r#"^I send one GraphQL request with (\d+) aliased "([^"]*)" mutations for pending_session_id "([^"]*)" and code "([^"]*)"$"#
)]
async fn aliased_two_factor(
    world: &mut AppWorld,
    count: usize,
    name: String,
    session: String,
    code: String,
) {
    let args = format!(
        "pendingSessionId: {}, twoFactorCode: {}",
        literal(&session),
        literal(&code)
    );
    send_aliased(world, count, &name, &args).await;
}
