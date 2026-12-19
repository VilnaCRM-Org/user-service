//! Steps of `security_headers.feature` and `cors.feature`: requests that carry an `Origin`, the
//! `GraphQL` batch guard and the body limit, in the PHP wording.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]

use cucumber::{given, when};
use serde_json::{Value, json};

use crate::steps::sign_in::signing_in;
use crate::steps::token_refresh::submitting_current;
use crate::world::AppWorld;

/// The origin of the local front end, which the test environment allows.
const DEFAULT_ORIGIN: &str = "http://localhost:3000";
/// The users of a page, the cheapest query that needs the caller.
const USER_COLLECTION: &str = "{ users { edges { node { id } } } }";
/// The users, with their e-mail addresses.
const USER_EMAILS: &str = "{ users { edges { node { email } } } }";

/// A preflight request for `path` from `origin`, which asks to send `headers` with `method`.
async fn preflight(world: &mut AppWorld, path: &str, origin: &str, headers: &str, method: &str) {
    world.add_request_header("origin", origin);
    world.add_request_header("access-control-request-method", method);
    world.add_request_header("access-control-request-headers", headers);
    world.send("OPTIONS", path, None, "").await;
}

#[when(expr = "an OPTIONS request is send to {string} with Origin header")]
async fn options_with_origin(world: &mut AppWorld, path: String) {
    preflight(world, &path, DEFAULT_ORIGIN, "Authorization", "GET").await;
}

#[when(
    expr = "an OPTIONS request is send to {string} with Origin header requesting headers {string}"
)]
async fn options_requesting_headers(world: &mut AppWorld, path: String, headers: String) {
    preflight(world, &path, DEFAULT_ORIGIN, &headers, "POST").await;
}

#[when(regex = r#"^an OPTIONS request is send to "([^"]*)" with Origin "([^"]*)"$"#)]
async fn options_with_given_origin(world: &mut AppWorld, path: String, origin: String) {
    preflight(world, &path, &origin, "Authorization", "GET").await;
}

#[when(regex = r#"^(GET|POST) request is sen[dt] to "([^"]*)" with Origin header$"#)]
async fn request_with_origin(world: &mut AppWorld, method: String, path: String) {
    world.add_request_header("origin", DEFAULT_ORIGIN);
    world.send(&method, &path, None, "").await;
}

#[when(expr = "GET request is send to {string} without Origin header")]
async fn get_without_origin(world: &mut AppWorld, path: String) {
    world.send("GET", &path, None, "").await;
}

#[given(expr = "signing in with email {string} and password {string} with Origin header")]
fn signing_in_with_origin(world: &mut AppWorld, email: String, password: String) {
    signing_in(world, email, password);
    world.add_request_header("origin", DEFAULT_ORIGIN);
}

#[given("submitting the refresh token to exchange with Origin header")]
fn submitting_with_origin(world: &mut AppWorld) {
    submitting_current(world);
    world.add_request_header("origin", DEFAULT_ORIGIN);
}

/// Sends `payload` as the raw JSON body of a `GraphQL` request.
async fn graphql_payload(world: &mut AppWorld, payload: &Value) {
    world
        .send(
            "POST",
            "/api/graphql",
            Some("application/json"),
            &payload.to_string(),
        )
        .await;
}

/// Sends a JSON array of `count` queries, which the batch guard refuses.
async fn batch(world: &mut AppWorld, queries: &[&str]) {
    let payload: Vec<Value> = queries
        .iter()
        .map(|query| json!({ "query": query }))
        .collect();
    graphql_payload(world, &Value::Array(payload)).await;
}

#[when("I send a GraphQL batch request as JSON array")]
async fn batch_of_two(world: &mut AppWorld) {
    batch(world, &[USER_COLLECTION, USER_EMAILS]).await;
}

#[when("I send a single GraphQL query for user collection")]
async fn single_query(world: &mut AppWorld) {
    graphql_payload(world, &json!({ "query": USER_COLLECTION })).await;
}

/// The size in bytes of a text such as `64KB`.
fn bytes_of(size: &str) -> usize {
    let size = size.trim().to_ascii_uppercase();
    let number: usize = size
        .trim_end_matches(|character: char| character.is_ascii_alphabetic())
        .parse()
        .expect("a number of units");
    if size.ends_with("KB") {
        number.saturating_mul(1024)
    } else if size.ends_with("MB") {
        number.saturating_mul(1024 * 1024)
    } else {
        number
    }
}

#[given(expr = "a request body larger than {word}")]
fn body_larger_than(world: &mut AppWorld, size: String) {
    let payload = "A".repeat(bytes_of(&size).saturating_add(1));
    let body = json!({
        "email": format!("{payload}@test.com"),
        "initials": payload,
        "password": "passWORD1",
    });
    world.set_request_body(body.to_string());
}
