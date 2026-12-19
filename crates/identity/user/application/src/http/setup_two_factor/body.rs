//! The request body of the setup (`SetupTwoFactorDto`): none, or an empty JSON object.

use axum::http::StatusCode;
use shared_application::http::Problem;
use utoipa::ToSchema;

/// The detail of the 400 document of a body that is not empty.
pub const BODY_NOT_ACCEPTED: &str = "This operation does not accept request body content.";

/// What a client may send to set up: nothing.
#[derive(Debug, Clone, ToSchema)]
#[schema(as = EmptyResponse::SetupTwoFactorDto)]
#[expect(
    clippy::empty_structs_with_brackets,
    reason = "the schema of the request body is an empty object, which a unit struct is not"
)]
pub struct SetupTwoFactorBody {}

/// Whether `body` is empty, `null` (the contract makes the body optional) or an empty JSON object, after trimming the whitespace PHP trims
/// (`EmptyJsonObjectRequestValidator`).
///
/// # Errors
///
/// 400 for anything else, among them a text that is not JSON.
pub fn assert_empty_body(body: &[u8]) -> Result<(), Problem> {
    let text = String::from_utf8_lossy(body);
    let trimmed = text.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\0' | '\u{0B}'));
    let empty = trimmed.is_empty()
        || serde_json::from_str::<serde_json::Value>(trimmed).is_ok_and(|value| {
            value.is_null() || value.as_object().is_some_and(serde_json::Map::is_empty)
        });
    if empty {
        Ok(())
    } else {
        Err(Problem::new(StatusCode::BAD_REQUEST).with_detail(BODY_NOT_ACCEPTED))
    }
}

#[cfg(test)]
mod tests;
