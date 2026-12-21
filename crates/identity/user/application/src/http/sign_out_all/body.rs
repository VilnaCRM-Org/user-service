//! The request body of the sign-out of every session (`SignOutAllDto`): none or a JSON object,
//! whose members are ignored (see [`assert_object_body`](crate::http::sign_out::body::assert_object_body)).

use utoipa::ToSchema;

/// What the contract says a client sends to sign out everywhere: nothing, or an object that is not read.
#[derive(Debug, Clone, Copy, ToSchema)]
#[expect(
    clippy::empty_structs_with_brackets,
    reason = "utoipa names a schema (`as`) only for a struct with braces; the contract has an empty object"
)]
#[schema(as = EmptyResponse::SignOutAllDto)]
pub struct SignOutAllBody {}
