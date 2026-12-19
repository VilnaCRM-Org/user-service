//! The request body of the regeneration (`RegenerateRecoveryCodesDto`): it has none; the type is
//! only the schema of the document.

use utoipa::ToSchema;

/// What a client may send to regenerate the codes: nothing.
#[derive(Debug, Clone, ToSchema)]
#[schema(as = EmptyResponse::RegenerateRecoveryCodesDto)]
#[expect(
    clippy::empty_structs_with_brackets,
    reason = "the schema of the request body is an empty object, which a unit struct is not"
)]
pub struct RegenerateRecoveryCodesBody {}
