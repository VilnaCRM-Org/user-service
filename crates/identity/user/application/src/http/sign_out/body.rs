//! The request body of the sign-out (`SignOutDto`): an empty object, which is never read.

use utoipa::ToSchema;

/// What the contract says a client sends to sign out: nothing.
#[derive(Debug, Clone, Copy, ToSchema)]
#[expect(
    clippy::empty_structs_with_brackets,
    reason = "utoipa names a schema (`as`) only for a struct with braces; the contract has an empty object"
)]
#[schema(as = EmptyResponse::SignOutDto)]
pub struct SignOutBody {}
