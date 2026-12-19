//! Request, status, body, header, cookie and JSON-field steps, in the PHP wording.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use cucumber::gherkin::Step;
use cucumber::{given, then, when};
use serde_json::Value;

use crate::world::AppWorld;

fn doc_string(step: &Step) -> &str {
    step.docstring
        .as_deref()
        .expect("the step has a doc string")
}

// "send" is the PHP wording, "sent" its correction: both are accepted.

#[when(regex = r#"^(\w+) request is sen[dt] to "([^"]*)"$"#)]
async fn request_is_sent(world: &mut AppWorld, method: String, path: String) {
    world.send(&method, &path, None, "").await;
}

#[when(regex = r#"^I send a "(\w+)" request to "([^"]*)"$"#)]
async fn i_send_a_request(world: &mut AppWorld, method: String, path: String) {
    world.send(&method, &path, None, "").await;
}

#[when(regex = r#"^(\w+) request is sen[dt] to "([^"]*)" with body:$"#)]
async fn request_is_sent_with_body(
    world: &mut AppWorld,
    step: &Step,
    method: String,
    path: String,
) {
    world
        .send(&method, &path, Some("application/json"), doc_string(step))
        .await;
}

#[when(regex = r#"^(\w+) request is sen[dt] to "([^"]*)" with content type "([^"]*)" and body:$"#)]
async fn request_is_sent_with_content_type(
    world: &mut AppWorld,
    step: &Step,
    method: String,
    path: String,
    content_type: String,
) {
    world
        .send(&method, &path, Some(&content_type), doc_string(step))
        .await;
}

#[then(expr = "the response status code should be {int}")]
fn status_should_be(world: &mut AppWorld, expected: u16) {
    assert_eq!(
        world.reply().status,
        expected,
        "body: {}",
        world.reply().body
    );
}

#[then(expr = "the response status code should not be {int}")]
fn status_should_not_be(world: &mut AppWorld, unexpected: u16) {
    assert_ne!(world.reply().status, unexpected);
}

#[then(expr = "the response should be RFC {int} problem+json")]
fn response_is_problem_json(world: &mut AppWorld, rfc: u16) {
    assert_eq!(rfc, 7807, "only RFC 7807 documents are problem+json");
    let reply = world.reply();
    let content_types = reply.header_values("content-type");
    assert!(
        content_types
            .iter()
            .any(|value| value.contains("application/problem+json")),
        "content type: {content_types:?}"
    );
    let json = reply.json();
    for member in ["title", "detail", "status"] {
        assert!(
            json.get(member).is_some(),
            "no `{member}` in {}",
            reply.body
        );
    }
}

#[then(expr = "the error message should be {string}")]
fn error_message_should_be(world: &mut AppWorld, message: String) {
    assert_eq!(
        world.reply().json().get("detail").and_then(Value::as_str),
        Some(message.as_str()),
        "body: {}",
        world.reply().body
    );
}

#[then(expr = "violation should be {string}")]
fn violation_should_be(world: &mut AppWorld, message: String) {
    let index = world.next_violation();
    let json = world.reply().json();
    assert_eq!(
        json.get("violations")
            .and_then(|violations| violations.get(index))
            .and_then(|violation| violation.get("message"))
            .and_then(Value::as_str),
        Some(message.as_str()),
        "body: {}",
        world.reply().body
    );
}

#[then(expr = "the response body should contain {string}")]
fn body_should_contain(world: &mut AppWorld, text: String) {
    assert_contains(world, &text);
}

#[then(expr = "the response should contain {string}")]
fn response_should_contain(world: &mut AppWorld, text: String) {
    assert_contains(world, &text);
}

#[then(expr = "the response should not contain {string}")]
fn response_should_not_contain(world: &mut AppWorld, text: String) {
    let text = world.substitute(&text);
    let body = &world.reply().body;
    assert!(!body.contains(&text), "the body contains {text:?}: {body}");
}

fn assert_contains(world: &AppWorld, text: &str) {
    let text = world.substitute(text);
    let body = &world.reply().body;
    assert!(
        body.contains(&text),
        "the body does not contain {text:?}: {body}"
    );
}

#[then(expr = "the response JSON should not have field {string}")]
fn json_should_not_have_field(world: &mut AppWorld, field: String) {
    assert!(
        world.reply().json().get(field.as_str()).is_none(),
        "body: {}",
        world.reply().body
    );
}

#[given(expr = "the response field {string} should be true")]
#[then(expr = "the response field {string} should be true")]
fn field_should_be_true(world: &mut AppWorld, field: String) {
    assert_field(world, &field, &Value::Bool(true));
}

#[given(expr = "the response field {string} should be false")]
#[then(expr = "the response field {string} should be false")]
fn field_should_be_false(world: &mut AppWorld, field: String) {
    assert_field(world, &field, &Value::Bool(false));
}

#[then(expr = "the response field {string} should be {int}")]
fn field_should_be_number(world: &mut AppWorld, field: String, expected: i64) {
    assert_field(world, &field, &Value::from(expected));
}

fn assert_field(world: &AppWorld, field: &str, expected: &Value) {
    assert_eq!(
        world.reply().json().get(field),
        Some(expected),
        "body: {}",
        world.reply().body
    );
}

// Headers.

#[then(expr = "the response should have header {string}")]
fn header_should_be_present(world: &mut AppWorld, name: String) {
    assert!(
        world.reply().headers.contains_key(name.as_str()),
        "header {name:?} is missing"
    );
}

#[then(expr = "the response should not have header {string}")]
fn header_should_be_absent(world: &mut AppWorld, name: String) {
    let values = world.reply().header_values(&name);
    assert!(values.is_empty(), "header {name:?} is present: {values:?}");
}

#[then(expr = "the response should have header {string} with value {string}")]
fn header_should_have_value(world: &mut AppWorld, name: String, value: String) {
    let values = world.reply().header_values(&name);
    assert!(
        values.contains(&value.as_str()),
        "header {name:?} is not {value:?}: {values:?}"
    );
}

#[then(expr = "the response should not have header {string} with value {string}")]
fn header_should_not_have_value(world: &mut AppWorld, name: String, value: String) {
    let values = world.reply().header_values(&name);
    assert!(
        !values.contains(&value.as_str()),
        "header {name:?} is {value:?}: {values:?}"
    );
}

#[then(expr = "the response should have header {string} containing {string}")]
fn header_should_contain_value(world: &mut AppWorld, name: String, text: String) {
    assert_header_contains(world, &name, &text);
}

#[then(expr = "the {string} header should contain {string}")]
fn named_header_should_contain(world: &mut AppWorld, name: String, text: String) {
    assert_header_contains(world, &name, &text);
}

#[then(expr = "the {string} header value should be {string}")]
fn named_header_value_should_be(world: &mut AppWorld, name: String, value: String) {
    header_should_have_value(world, name, value);
}

#[then(expr = "the {string} header should not be {string}")]
fn named_header_should_not_be(world: &mut AppWorld, name: String, value: String) {
    header_should_not_have_value(world, name, value);
}

#[then(expr = "the {string} header value should be a positive integer")]
fn named_header_should_be_positive(world: &mut AppWorld, name: String) {
    let values = world.reply().header_values(&name);
    assert!(
        values
            .iter()
            .any(|value| value.parse::<u64>().is_ok_and(|number| number > 0)),
        "header {name:?} is not a positive integer: {values:?}"
    );
}

fn assert_header_contains(world: &AppWorld, name: &str, text: &str) {
    let values = world.reply().header_values(name);
    assert!(
        values.iter().any(|value| value.contains(text)),
        "header {name:?} does not contain {text:?}: {values:?}"
    );
}

// Cookies.

#[then(expr = "the response should have a Set-Cookie header for {string}")]
fn cookie_should_be_set(world: &mut AppWorld, name: String) {
    let cookies = world.reply().header_values("set-cookie");
    assert!(
        cookies
            .iter()
            .any(|cookie| cookie.starts_with(&format!("{name}="))),
        "no Set-Cookie for {name:?}: {cookies:?}"
    );
}

#[then(expr = "the response should not have a Set-Cookie header for {string}")]
fn cookie_should_not_be_set(world: &mut AppWorld, name: String) {
    let cookies = world.reply().header_values("set-cookie");
    assert!(
        !cookies
            .iter()
            .any(|cookie| cookie.starts_with(&format!("{name}="))),
        "a Set-Cookie for {name:?}: {cookies:?}"
    );
}

#[then(expr = "the Set-Cookie header should contain {string}")]
fn cookies_should_contain(world: &mut AppWorld, text: String) {
    // The names of the attributes of a cookie are case-insensitive: `HttpOnly` is sent as
    // `httponly`.
    let cookies = world.reply().header_values("set-cookie");
    let wanted = text.to_ascii_lowercase();
    assert!(
        cookies
            .iter()
            .any(|cookie| cookie.to_ascii_lowercase().contains(&wanted)),
        "no Set-Cookie contains {text:?}: {cookies:?}"
    );
}

#[then(expr = "the Set-Cookie header should not contain {string}")]
fn cookies_should_not_contain(world: &mut AppWorld, text: String) {
    let cookies = world.reply().header_values("set-cookie");
    assert!(
        !cookies.iter().any(|cookie| cookie.contains(&text)),
        "a Set-Cookie contains {text:?}: {cookies:?}"
    );
}
