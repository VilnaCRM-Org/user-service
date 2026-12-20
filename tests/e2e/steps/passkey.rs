//! Steps of the passkey features (`passkey_*.feature`), in the PHP wording.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]

use cucumber::given;
use serde_json::{Map, Value, json};

use crate::world::AppWorld;

pub(crate) mod management;
pub(crate) mod registration;

/// The body of the first step of a passkey sign-up with a field the contract does not have
/// (`AuthenticationInputContext::submittingPasskeySignUpOptionsWithUnknownField`).
fn options_with_unknown_field(email: &str, field: &str) -> String {
    let mut body = Map::new();
    body.insert("email".to_owned(), json!(email));
    body.insert("initials".to_owned(), json!("x"));
    body.insert(field.to_owned(), Value::Bool(false));
    Value::Object(body).to_string()
}

#[given(expr = "submitting passkey sign-up options for {string} with unknown field {string}")]
fn unknown_field(world: &mut AppWorld, email: String, field: String) {
    world.set_request_body(options_with_unknown_field(&email, &field));
}
