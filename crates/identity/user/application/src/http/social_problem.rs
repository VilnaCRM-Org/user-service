//! The problem documents of the social operations, as the contract documents them: each carries
//! the stable `error_code` besides the usual members.

use serde::Serialize;
use utoipa::ToSchema;

/// A problem document with the `error_code` of the failure of a social flow.
#[derive(Debug, Serialize, ToSchema)]
pub struct SocialProblem {
    /// `/errors/{status}`.
    r#type: String,
    /// `An error occurred`.
    title: String,
    /// A static text; it never holds what a provider said.
    detail: String,
    /// The HTTP status.
    status: u16,
    /// The stable code of the failure.
    error_code: String,
}

/// The `error_code` of a 409 of the callback.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[expect(
    missing_docs,
    reason = "a doc comment on a variant wraps its schema in a `oneOf`, which the contract snapshot does not have"
)]
pub enum ConflictCode {
    DuplicateEmail,
    UnconfirmedAccountLink,
    SocialIdentityUnlinked,
    ProviderAlreadyLinked,
    ProviderAccountAlreadyLinked,
}

/// A problem document of a 409 of the callback.
#[derive(Debug, Serialize, ToSchema)]
pub struct SocialConflictProblem {
    /// `/errors/409`.
    r#type: String,
    /// `An error occurred`.
    title: String,
    /// A static text.
    detail: String,
    /// `409`.
    status: u16,
    // No doc comment: it would wrap the enum in an `allOf` with the text.
    #[schema(inline)]
    error_code: ConflictCode,
}

/// The `error_code` of a 422 of the callback.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[expect(
    missing_docs,
    reason = "a doc comment on a variant wraps its schema in a `oneOf`, which the contract snapshot does not have"
)]
pub enum RejectionCode {
    InvalidState,
    ProviderEmailUnavailable,
    UnverifiedProviderEmail,
}

/// A problem document of a 422 of the callback.
#[derive(Debug, Serialize, ToSchema)]
pub struct SocialRejectionProblem {
    /// `/errors/422`.
    r#type: String,
    /// `An error occurred`.
    title: String,
    /// A static text.
    detail: String,
    /// `422`.
    status: u16,
    // No doc comment: it would wrap the enum in an `allOf` with the text.
    #[schema(inline)]
    error_code: RejectionCode,
}

/// A problem document of the start of a link, whose `error_code` is there for some failures only.
#[derive(Debug, Serialize, ToSchema)]
pub struct SocialLinkProblem {
    /// `/errors/{status}`.
    r#type: String,
    /// `An error occurred`.
    title: String,
    /// A static text.
    detail: String,
    /// The HTTP status.
    status: u16,
    /// The stable code of the failure, when it has one.
    #[schema(nullable = false)]
    error_code: Option<String>,
}
