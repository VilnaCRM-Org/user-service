//! The request body of the sign-out (`SignOutDto`): none or a JSON object, whose members are ignored.

use axum::http::StatusCode;
use serde_json::Value;
use shared_application::http::Problem;
use utoipa::ToSchema;

/// The detail of the 400 document of a body that is not JSON.
pub const BODY_NOT_JSON: &str = "Invalid JSON body.";

/// The detail of the 400 document of a body that is JSON but not an object.
pub const BODY_NOT_AN_OBJECT: &str = "The request body must be a JSON object.";

/// What the contract says a client sends to sign out: nothing, or an object that is not read.
#[derive(Debug, Clone, Copy, ToSchema)]
#[expect(
    clippy::empty_structs_with_brackets,
    reason = "utoipa names a schema (`as`) only for a struct with braces; the contract has an empty object"
)]
#[schema(as = EmptyResponse::SignOutDto)]
pub struct SignOutBody {}

/// Whether `body` is empty or a JSON object.
///
/// The whitespace PHP trims is trimmed first; the members of the object are not read (the sign-out
/// takes no input). A literal `null` is a 400, as in the operations that take no body at all.
///
/// # Errors
///
/// 400 for a text that is not JSON, and for JSON that is not an object (`null`, an array, a
/// string, a number or a boolean).
pub fn assert_object_body(body: &[u8]) -> Result<(), Problem> {
    let text = String::from_utf8_lossy(body);
    let trimmed = text.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\0' | '\u{0B}'));
    if trimmed.is_empty() {
        return Ok(());
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(Value::Object(_)) => Ok(()),
        Ok(_) => Err(Problem::new(StatusCode::BAD_REQUEST).with_detail(BODY_NOT_AN_OBJECT)),
        Err(_) => Err(Problem::new(StatusCode::BAD_REQUEST).with_detail(BODY_NOT_JSON)),
    }
}
