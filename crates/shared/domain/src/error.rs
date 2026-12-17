//! Error alias used at port boundaries and the formatter of an error chain.

/// A boxed error that can cross threads.
pub type BoxError = Box<dyn std::error::Error + Send + Sync + 'static>;

/// Formats `cause` and every error behind it, outermost first, joined by `": "`.
///
/// Many SDK errors have a fixed top-level text (`service error`, `dispatch failure`) and keep the
/// real reason in their source, so a log entry that must say what went wrong formats the chain.
#[must_use]
pub fn error_chain(cause: &(dyn std::error::Error + 'static)) -> String {
    std::iter::successors(Some(cause), |error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}

/// The kind of failure, which decides how a client sees it and whether a retry can help.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorClass {
    /// The input is malformed or breaks a rule.
    Validation,
    /// The caller is not authenticated.
    Unauthenticated,
    /// The caller is authenticated but not allowed.
    Forbidden,
    /// The resource does not exist.
    NotFound,
    /// The request conflicts with the current state.
    Conflict,
    /// The caller sent too many requests.
    RateLimited,
    /// A dependency failed in a way that a later attempt can fix.
    Transient,
    /// The service is wrong; a later attempt does not help.
    Internal,
}

impl ErrorClass {
    /// Whether repeating the same operation later can succeed.
    #[must_use]
    pub const fn is_retryable(self) -> bool {
        matches!(self, Self::Transient | Self::RateLimited)
    }
}

/// An error that knows its class.
pub trait Classified: std::error::Error {
    /// The class of the failure.
    fn class(&self) -> ErrorClass;
}

#[cfg(test)]
mod tests;
